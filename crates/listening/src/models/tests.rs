use super::*;
use std::net::TcpListener;

fn archive(directory: &Path, entries: &[(&str, tar::EntryType, &[u8])]) -> PathBuf {
    let path = directory.join("candidate.part");
    let writer =
        bzip2::write::BzEncoder::new(File::create(&path).unwrap(), bzip2::Compression::fast());
    let mut builder = tar::Builder::new(writer);
    for (name, kind, data) in entries {
        let mut header = tar::Header::new_gnu();
        header.set_size(data.len() as u64);
        header.set_mode(0o644);
        header.set_entry_type(*kind);
        if kind.is_symlink() {
            header.set_link_name("outside").unwrap();
        }
        header.set_cksum();
        builder.append_data(&mut header, name, *data).unwrap();
    }
    builder.into_inner().unwrap().finish().unwrap();
    path
}

#[test]
fn corrupt_download_never_replaces_an_existing_model() {
    let directory = tempfile::tempdir().unwrap();
    let store = ModelStore::new(directory.path().to_path_buf()).unwrap();
    let manifest = model(crate::catalog::DEFAULT_MODEL).unwrap();
    let current = store.path(&manifest.id).unwrap();
    fs::create_dir(&current).unwrap();
    fs::write(current.join("installed.json"), b"existing receipt").unwrap();
    let candidate = directory.path().join("bad.part");
    fs::write(&candidate, b"truncated download").unwrap();
    assert!(
        store
            .install_archive(manifest, &candidate)
            .unwrap_err()
            .contains("校验失败")
    );
    assert_eq!(
        fs::read(current.join("installed.json")).unwrap(),
        b"existing receipt"
    );
    assert!(!candidate.exists());
}

#[test]
fn archive_rejects_links_duplicates_and_missing_required_files_before_inference() {
    let directory = tempfile::tempdir().unwrap();
    let store = ModelStore::new(directory.path().to_path_buf()).unwrap();
    let manifest = model(crate::catalog::DEFAULT_MODEL).unwrap();
    let name = format!("{}/{}", manifest.id, manifest.model_file);
    for (entries, expected) in [
        (
            vec![(name.as_str(), tar::EntryType::Symlink, &b""[..])],
            "链接",
        ),
        (
            vec![
                (name.as_str(), tar::EntryType::Regular, &b"first"[..]),
                (name.as_str(), tar::EntryType::Regular, &b"second"[..]),
            ],
            "重复文件",
        ),
        (
            vec![(name.as_str(), tar::EntryType::Regular, &b"model"[..])],
            "缺少",
        ),
    ] {
        let candidate = archive(directory.path(), &entries);
        let stage = tempfile::tempdir().unwrap();
        assert!(
            store
                .extract_and_check(manifest, &candidate, stage.path())
                .unwrap_err()
                .contains(expected)
        );
        assert!(!stage.path().join("installed.json").exists());
    }
}

#[test]
fn wrong_resume_range_preserves_the_partial_download() {
    let directory = tempfile::tempdir().unwrap();
    let store = ModelStore::new(directory.path().to_path_buf()).unwrap();
    let mut manifest = model(crate::catalog::DEFAULT_MODEL).unwrap().clone();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    manifest.url = format!("http://{}/model", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut input = [0; 4096];
        let length = stream.read(&mut input).unwrap();
        assert!(
            String::from_utf8_lossy(&input[..length])
                .to_lowercase()
                .contains("range: bytes=7-")
        );
        stream.write_all(b"HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-2/10\r\nContent-Length: 3\r\nConnection: close\r\n\r\nnew").unwrap();
    });
    let partial = directory.path().join(format!("{}.part", manifest.id));
    fs::write(&partial, b"partial").unwrap();
    assert!(
        store
            .download_inner(&manifest)
            .unwrap_err()
            .contains("续传范围")
    );
    server.join().unwrap();
    assert_eq!(fs::read(partial).unwrap(), b"partial");
}

#[test]
fn cancellation_and_active_model_removal_are_recoverable() {
    let directory = tempfile::tempdir().unwrap();
    let store = ModelStore::new(directory.path().to_path_buf()).unwrap();
    store.cancel();
    assert!(store.check_cancel().is_err());
    store.cancel.store(false, Ordering::Release);
    assert!(store.check_cancel().is_ok());
    *store.active.lock().unwrap() = crate::catalog::DEFAULT_MODEL.into();
    assert!(
        store
            .delete(crate::catalog::DEFAULT_MODEL)
            .unwrap_err()
            .contains("停止听书")
    );
}

#[test]
fn receipt_cannot_hide_missing_required_lexicons() {
    let directory = tempfile::tempdir().unwrap();
    let store = ModelStore::new(directory.path().to_path_buf()).unwrap();
    let manifest = model(crate::catalog::DEFAULT_MODEL).unwrap();
    let path = store.path(&manifest.id).unwrap();
    fs::create_dir(&path).unwrap();
    fs::write(path.join(&manifest.model_file), b"fixture").unwrap();
    let receipt = Receipt {
        archive_sha256: manifest.sha256.clone(),
        files: BTreeMap::from([(
            manifest.model_file.clone(),
            digest_file(&path.join(&manifest.model_file)).unwrap(),
        )]),
    };
    fs::write(
        path.join("installed.json"),
        serde_json::to_vec(&receipt).unwrap(),
    )
    .unwrap();
    assert!(store.verify(&manifest.id).unwrap_err().contains("重新安装"));
}
