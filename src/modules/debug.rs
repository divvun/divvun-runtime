use std::{collections::HashMap, sync::Arc, time::Duration};

use async_trait::async_trait;
use divvun_runtime_macros::rt_command;
use tokio::task::JoinHandle;

use crate::ast;

use super::{
    CommandRunner, Context, Envelope, Error, Inbox, Interrupt, PipelineEvent, PipelineValue,
    PipelineValueRx, PipelineValueTx, PipelineValues, Tap,
};

// [spec:drt:sem:debug.trickle]
/// Streaming test command: trickles `count` values out one at a time, with
/// `delay_ms` between each. The body of each emitted value is the input
/// string suffixed with `"#N"` where N is the index.
///
/// Exists so cancellation can be tested end-to-end before any real streaming
/// command lands (e.g. the upcoming streaming `speech::tts`). Doubles as the
/// reference implementation pattern for `forward_stream` overrides: each
/// delay runs under `Inbox::watch`, so a Cancel for the input arriving
/// mid-emission halts its values, and the command carries on with the next
/// input.
#[derive(facet::Facet)]
pub struct Trickle {
    /// Number of values given for each input.
    pub count: u32,
    /// Milliseconds to wait before giving each value.
    pub delay_ms: u64,
}

// [spec:drt:sem:debug.trickle]
#[rt_command(
    module = "debug",
    name = "trickle",
    output = "String",
    args = [count = "Int", delay_ms = "Int"]
)]
impl Trickle {
    // [spec:drt:req:debug.trickle.args]
    /// Builds the command from its `count` and `delay_ms` arguments. Fails if
    /// either is missing, not an integer or negative, or if `count` is more
    /// than `u32::MAX`, with an error at that argument.
    pub async fn new(
        _context: Arc<Context>,
        kwargs: HashMap<String, ast::Arg>,
    ) -> Result<Arc<dyn CommandRunner + Send + Sync>, Error> {
        let count = kwargs
            .get("count")
            .and_then(|x| x.value.as_ref())
            .and_then(|x| x.try_as_int())
            .ok_or_else(|| Error::msg("Missing count").at("pipeline.json", "/args/count"))?;
        let count = u32::try_from(count).map_err(|_| {
            Error::msg(format!(
                "count is {count}, but must be from 0 to {}",
                u32::MAX
            ))
            .at("pipeline.json", "/args/count")
        })?;
        let delay_ms = kwargs
            .get("delay_ms")
            .and_then(|x| x.value.as_ref())
            .and_then(|x| x.try_as_int())
            .ok_or_else(|| Error::msg("Missing delay_ms").at("pipeline.json", "/args/delay_ms"))?;
        let delay_ms = u64::try_from(delay_ms).map_err(|_| {
            Error::msg(format!("delay_ms is {delay_ms}, but must not be negative"))
                .at("pipeline.json", "/args/delay_ms")
        })?;
        Ok(Arc::new(Self { count, delay_ms }))
    }
}

// [spec:drt:sem:debug.trickle]
// [spec:drt:req:debug.trickle.cancel]
#[async_trait]
impl CommandRunner for Trickle {
    async fn forward(
        self: Arc<Self>,
        _input: PipelineValue,
        _config: Arc<serde_json::Value>,
    ) -> Result<PipelineValues, Error> {
        // forward() is unused — we override forward_stream so we can emit
        // values over time and react to mid-stream Cancel events.
        Err(Error::msg("debug::trickle uses forward_stream"))
    }

    fn forward_stream(
        self: Arc<Self>,
        input_rx: PipelineValueRx,
        output: PipelineValueTx,
        _tap: Option<Tap>,
        _config: Arc<serde_json::Value>,
    ) -> JoinHandle<Result<(), Error>> {
        let name = self.name().to_string();
        let count = self.count;
        let delay = Duration::from_millis(self.delay_ms);

        tokio::spawn(async move {
            tracing::debug!("{name}: forward_stream task started");
            let mut inbox = Inbox::new(input_rx);
            loop {
                let Envelope { input, event } = inbox.next().await?;
                match event {
                    PipelineEvent::Value(value) => {
                        if inbox.cancelled(input) {
                            continue;
                        }
                        let s = match value.try_into_string() {
                            Ok(s) => s,
                            Err(e) => {
                                let event = PipelineEvent::Error(e);
                                output.send(Envelope { input, event }).await?;
                                continue;
                            }
                        };
                        for i in 0..count {
                            // Tokio's timer would wait a millisecond for a
                            // zero delay; a yield still lets the inbox read.
                            let wait = async {
                                if delay.is_zero() {
                                    tokio::task::yield_now().await
                                } else {
                                    crate::util::time::sleep(delay).await
                                }
                            };
                            match inbox.watch(input, wait).await? {
                                Ok(()) => {
                                    let event = PipelineEvent::Value(format!("{s}#{i}").into());
                                    output.send(Envelope { input, event }).await?;
                                }
                                Err(Interrupt::Cancelled) => {
                                    tracing::debug!("{name}: Cancel mid-emission at i={i}");
                                    break;
                                }
                                Err(Interrupt::Closed) => {
                                    tracing::debug!("{name}: Close mid-emission at i={i}");
                                    output.send(Envelope::close()).await?;
                                    return Ok(());
                                }
                            }
                        }
                    }
                    PipelineEvent::Close => {
                        output.send(Envelope::close()).await?;
                        break;
                    }
                    // The input's Finish, Cancel or Error, passed on in its turn.
                    event => {
                        output.send(Envelope { input, event }).await?;
                    }
                }
            }
            Ok(())
        })
    }

    fn name(&self) -> &'static str {
        "debug::trickle"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::sync::mpsc;

    fn envelope(input: u64, event: PipelineEvent) -> Envelope {
        Envelope { input, event }
    }

    /// A stage's channels: the sender and receiver of its input, and its
    /// output, whose channel holds `capacity` events, with that channel's
    /// receiver.
    fn channels(
        capacity: usize,
    ) -> (
        mpsc::Sender<Envelope>,
        PipelineValueRx,
        PipelineValueTx,
        mpsc::Receiver<Envelope>,
    ) {
        let (in_tx, in_rx) = mpsc::channel(16);
        let (out_tx, out_rx) = mpsc::channel(capacity);
        let output = PipelineValueTx {
            consumers: vec![out_tx],
        };
        (in_tx, in_rx, output, out_rx)
    }

    fn cancels_and_carries_on(seen: Vec<String>) -> Result<(), String> {
        let want = [
            "1: a#0",
            "1: a#1",
            "1: a#2",
            "cancelled by 1: Cancel",
            "after the Cancel: None",
            "2: b#0",
            "exited after the Close",
        ];
        if seen == want {
            Ok(())
        } else {
            Err(format!("saw {seen:#?}, want {want:#?}"))
        }
    }

    // [spec:drt:sem:debug.trickle/test]
    // [spec:drt:req:debug.trickle.cancel/test]
    #[tokio::test(flavor = "multi_thread")]
    async fn cancel_stops_emission_keeps_command_alive() -> Result<(), String> {
        async fn step() -> Vec<String> {
            let (in_tx, in_rx, output, mut out_rx) = channels(256);
            let trickle = Trickle {
                count: 100,
                delay_ms: 10,
            };
            let handle = Arc::new(trickle).forward_stream(in_rx, output, None, Arc::new(json!({})));
            in_tx
                .send(envelope(
                    1,
                    PipelineEvent::Value(PipelineValue::String("a".into())),
                ))
                .await
                .expect("send input");
            in_tx
                .send(envelope(1, PipelineEvent::Finish))
                .await
                .expect("send finish");
            let mut seen = Vec::new();
            let mut values = 0;
            while values < 3 {
                let out = tokio::time::timeout(Duration::from_secs(2), out_rx.recv())
                    .await
                    .expect("timed out waiting for value")
                    .expect("recv");
                if let PipelineEvent::Value(PipelineValue::String(_)) = out.event {
                    values += 1;
                }
                seen.push(format!("{}: {}", out.input, out.event));
            }

            // Input 1's Finish and Cancel come through, and no more of its
            // values after them.
            in_tx
                .send(envelope(1, PipelineEvent::Cancel))
                .await
                .expect("send cancel");
            let cancelled_by = loop {
                match tokio::time::timeout(Duration::from_millis(500), out_rx.recv()).await {
                    // A value already on its way before the Cancel was read.
                    Ok(Some(Envelope { input: 1, event }))
                        if !matches!(event, PipelineEvent::Cancel) =>
                    {
                        continue;
                    }
                    Ok(Some(out)) => break format!("{}: {}", out.input, out.event),
                    Ok(None) | Err(_) => break "nothing".to_string(),
                }
            };
            seen.push(format!("cancelled by {cancelled_by}"));
            let after_cancel =
                match tokio::time::timeout(Duration::from_millis(80), out_rx.recv()).await {
                    Ok(Some(Envelope {
                        event: PipelineEvent::Value(PipelineValue::String(s)),
                        ..
                    })) => Some(s),
                    _ => None,
                };
            seen.push(format!("after the Cancel: {after_cancel:?}"));

            in_tx
                .send(envelope(
                    2,
                    PipelineEvent::Value(PipelineValue::String("b".into())),
                ))
                .await
                .expect("send second input");
            let out = tokio::time::timeout(Duration::from_secs(1), out_rx.recv())
                .await
                .expect("the command emits for the next input")
                .expect("recv");
            seen.push(format!("{}: {}", out.input, out.event));

            in_tx.send(Envelope::close()).await.expect("send close");
            let exited = tokio::time::timeout(Duration::from_secs(1), handle).await;
            seen.push(match exited {
                Ok(_) => "exited after the Close".to_string(),
                Err(_) => "still running a second after the Close".to_string(),
            });
            seen
        }
        cancels_and_carries_on(step().await)
    }

    fn waits_and_loses_nothing(seen: Vec<String>) -> Result<(), String> {
        let mut want = vec!["4 queued".to_string(), "waiting".to_string()];
        want.extend((0..100).map(|i| format!("a#{i}")));
        want.push("Finish".to_string());
        if seen == want {
            Ok(())
        } else {
            Err(format!("saw {seen:?}, want {want:?}"))
        }
    }

    // [spec:drt:req:pipeline.handle.lossless/test]
    #[tokio::test(flavor = "multi_thread")]
    async fn a_stage_waits_for_room_and_loses_nothing() -> Result<(), String> {
        async fn step() -> Vec<String> {
            let (in_tx, in_rx, output, mut out_rx) = channels(4);
            let trickle = Trickle {
                count: 100,
                delay_ms: 0,
            };
            let handle = Arc::new(trickle).forward_stream(in_rx, output, None, Arc::new(json!({})));
            let value = PipelineEvent::Value(PipelineValue::String("a".into()));
            in_tx.send(envelope(1, value)).await.unwrap();
            in_tx
                .send(envelope(1, PipelineEvent::Finish))
                .await
                .unwrap();

            tokio::time::sleep(Duration::from_millis(100)).await;
            let state = if handle.is_finished() {
                "stopped"
            } else {
                "waiting"
            };
            let mut seen = vec![format!("{} queued", out_rx.len()), state.to_string()];
            loop {
                let out = tokio::time::timeout(Duration::from_secs(2), out_rx.recv())
                    .await
                    .expect("the stage goes on as the channel empties")
                    .expect("the stage is running");
                let value = matches!(out.event, PipelineEvent::Value(PipelineValue::String(_)));
                seen.push(out.event.to_string());
                if !value {
                    return seen;
                }
            }
        }
        waits_and_loses_nothing(step().await)
    }
}
