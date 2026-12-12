use super::*;

#[test]
fn audio_buffer_serializes_as_float_wav() {
    let audio = AudioBuffer {
        samples: vec![-0.5, 0.25],
        sample_rate: 22_050,
        channels: 1,
        word_timings: vec![AudioWordTiming {
            word: "test".into(),
            start_sample: 0,
            end_sample: 2,
        }],
    };
    let wav = audio.to_wav_bytes().unwrap();
    let mut reader = hound::WavReader::new(std::io::Cursor::new(wav)).unwrap();

    assert_eq!(reader.spec().sample_rate, 22_050);
    assert_eq!(reader.spec().channels, 1);
    assert_eq!(reader.spec().bits_per_sample, 32);
    assert_eq!(reader.spec().sample_format, hound::SampleFormat::Float);
    assert_eq!(
        reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .unwrap(),
        audio.samples
    );
}

fn resolves_assets_and_dev_paths(seen: Vec<String>) -> Result<(), String> {
    let want = [
        "resolve model.bin: assets/model.bin",
        "resolve @dev-model.bin: dev-model.bin",
        "map model.bin: asset model",
        "map @dev-model.bin: dev model",
        "read model.bin: Some(\"asset model\")",
        "read @dev-model.bin: Some(\"dev model\")",
        "read missing.bin: None",
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("saw {seen:#?}, want {want:#?}"))
    }
}

// [spec:drt:def:bundle.assets+1/test]
// [spec:drt:req:bundle.assets.dev-paths/test]
// [spec:drt:req:bundle.assets.read/test]
#[cfg(feature = "fs")]
#[tokio::test]
async fn memory_map_file_resolves_asset_and_dev_paths() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let temp = tempfile::tempdir().unwrap();
        let assets = temp.path().join("assets");
        std::fs::create_dir(&assets).unwrap();
        std::fs::write(assets.join("model.bin"), b"asset model").unwrap();
        std::fs::write(temp.path().join("dev-model.bin"), b"dev model").unwrap();
        let context = Context {
            data: DataRef::Path(temp.path().to_path_buf()),
            dev: true,
            base_path: Some(temp.path().to_path_buf()),
        };
        let mut seen = Vec::new();
        for path in ["model.bin", "@dev-model.bin"] {
            let resolved = context.resolve_path(path).unwrap();
            let within = resolved.strip_prefix(temp.path()).unwrap_or(&resolved);
            let within: Vec<_> = within.iter().map(|c| c.to_string_lossy()).collect();
            seen.push(format!("resolve {path}: {}", within.join("/")));
        }
        for path in ["model.bin", "@dev-model.bin"] {
            let bytes = context.memory_map_file(path).await.unwrap();
            let bytes = bytes.as_slice().unwrap();
            seen.push(format!("map {path}: {}", String::from_utf8_lossy(&bytes)));
        }
        for path in ["model.bin", "@dev-model.bin", "missing.bin"] {
            let read = context.load_file_optional(path).await.unwrap();
            let read = read.as_deref().map(String::from_utf8_lossy);
            seen.push(format!("read {path}: {read:?}"));
        }
        seen
    }
    resolves_assets_and_dev_paths(step().await)
}
