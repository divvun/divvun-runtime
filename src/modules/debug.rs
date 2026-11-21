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
                                output
                                    .send(Envelope { input, event })
                                    .map_err(Error::wrap)?;
                                continue;
                            }
                        };
                        for i in 0..count {
                            match inbox.watch(input, crate::util::time::sleep(delay)).await? {
                                Ok(()) => {
                                    let event = PipelineEvent::Value(format!("{s}#{i}").into());
                                    output
                                        .send(Envelope { input, event })
                                        .map_err(Error::wrap)?;
                                }
                                Err(Interrupt::Cancelled) => {
                                    tracing::debug!("{name}: Cancel mid-emission at i={i}");
                                    break;
                                }
                                Err(Interrupt::Closed) => {
                                    tracing::debug!("{name}: Close mid-emission at i={i}");
                                    output.send(Envelope::close()).map_err(Error::wrap)?;
                                    return Ok(());
                                }
                            }
                        }
                    }
                    PipelineEvent::Close => {
                        output.send(Envelope::close()).map_err(Error::wrap)?;
                        break;
                    }
                    // The input's Finish, Cancel or Error, passed on in its turn.
                    event => {
                        output
                            .send(Envelope { input, event })
                            .map_err(Error::wrap)?;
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
    use tokio::sync::broadcast;

    fn envelope(input: u64, event: PipelineEvent) -> Envelope {
        Envelope { input, event }
    }

    // [spec:drt:sem:debug.trickle/test]
    // [spec:drt:req:debug.trickle.cancel/test]
    #[tokio::test(flavor = "multi_thread")]
    async fn cancel_stops_emission_keeps_command_alive() {
        let trickle = Arc::new(Trickle {
            count: 100,
            delay_ms: 10,
        });
        let (in_tx, in_rx) = broadcast::channel(16);
        let (out_tx, mut out_rx) = broadcast::channel(256);
        let handle = trickle
            .clone()
            .forward_stream(in_rx, out_tx, None, Arc::new(json!({})));

        // 1. Send input 1, "a", and its Finish; collect a few values.
        in_tx
            .send(envelope(
                1,
                PipelineEvent::Value(PipelineValue::String("a".into())),
            ))
            .expect("send input");
        in_tx
            .send(envelope(1, PipelineEvent::Finish))
            .expect("send finish");

        let mut received: Vec<String> = Vec::new();
        while received.len() < 3 {
            let out = tokio::time::timeout(Duration::from_secs(2), out_rx.recv())
                .await
                .expect("timed out waiting for value")
                .expect("recv");
            assert_eq!(out.input, 1, "a value of input 1 carries its id");
            if let PipelineEvent::Value(PipelineValue::String(s)) = out.event {
                received.push(s);
            }
        }
        assert_eq!(
            received,
            vec!["a#0".to_string(), "a#1".to_string(), "a#2".to_string()]
        );

        // 2. Cancel input 1: its Finish and its Cancel come through, and no
        //    more of its values after them.
        in_tx
            .send(envelope(1, PipelineEvent::Cancel))
            .expect("send cancel");

        let mut saw_cancel = false;
        loop {
            match tokio::time::timeout(Duration::from_millis(500), out_rx.recv()).await {
                Ok(Ok(Envelope {
                    input: 1,
                    event: PipelineEvent::Cancel,
                })) => {
                    saw_cancel = true;
                    break;
                }
                // A value already on its way before the Cancel was read.
                Ok(Ok(Envelope { input: 1, .. })) => continue,
                Ok(Ok(other)) => panic!("unexpected {other:?}"),
                Ok(Err(_)) | Err(_) => break,
            }
        }
        assert!(saw_cancel, "expected the Cancel for input 1");

        let res = tokio::time::timeout(Duration::from_millis(80), out_rx.recv()).await;
        if let Ok(Ok(Envelope {
            event: PipelineEvent::Value(PipelineValue::String(s)),
            ..
        })) = res
        {
            panic!("got '{s}' after the Cancel — emission did not stop");
        }

        // 3. Input 2, "b": the command is alive, and its values carry its id.
        in_tx
            .send(envelope(
                2,
                PipelineEvent::Value(PipelineValue::String("b".into())),
            ))
            .expect("send second input");

        let out = tokio::time::timeout(Duration::from_secs(1), out_rx.recv())
            .await
            .expect("the command emits for the next input")
            .expect("recv");
        assert_eq!(out.input, 2);
        assert!(
            matches!(&out.event, PipelineEvent::Value(PipelineValue::String(s)) if s == "b#0"),
            "got {out:?}"
        );

        // 4. Close: the task exits.
        in_tx.send(Envelope::close()).expect("send close");
        let join = tokio::time::timeout(Duration::from_secs(1), handle).await;
        assert!(join.is_ok(), "task did not exit after Close within timeout");
    }
}
