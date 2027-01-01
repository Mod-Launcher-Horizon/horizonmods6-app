//! Talking to the update server of the app itself.
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri_plugin_updater::{Result, Updater, UpdaterBuilder};

/// How long the server may say nothing at all. Left to itself the updater waits for ever: the list of mod updates, which comes
/// with the answer, would never show, and a download that stands still could not be tried again.
const SILENCE: Duration = if cfg!(test) { Duration::from_millis(500) } else { Duration::from_secs(30) };

pub fn updater(ours: UpdaterBuilder) -> Result<Updater> {
    ours.configure_client(|c| c.connect_timeout(SILENCE).read_timeout(SILENCE)).build()
}

/// The newer version there is, if any. An answer that is not a list of versions (an error page of the server, a sign-in page of
/// a network) is no answer: it does not mean that this version is the newest.
pub async fn newer(updater: &Updater) -> std::result::Result<Option<String>, ()> {
    updater.check().await.map(|found| found.map(|u| u.version)).map_err(|_| ())
}

/// The installers of earlier updates. On Windows the updater puts each one in a folder of its own in the temporary folder, starts
/// it and ends the app, so nobody takes it away: every update would leave another one there.
/// A folder: `<name>-<version>-updater-<six random letters>`, and in it `<name>-<version>-installer.exe`.
fn old_installers(temp: &Path, name: &str) -> Vec<(PathBuf, PathBuf)> {
    let Ok(there) = std::fs::read_dir(temp) else { return Vec::new() };
    let ours = |e: std::fs::DirEntry| {
        let (dir, folder) = (e.path(), e.file_name().into_string().ok()?);
        let (version, random) = folder.strip_prefix(name)?.strip_prefix('-')?.rsplit_once("-updater-")?;
        // a link is not a folder here
        let fits = semver::Version::parse(version).is_ok() && random.len() == 6 && random.bytes().all(|b| b.is_ascii_alphanumeric()) && e.file_type().ok()?.is_dir();
        fits.then(|| (dir.join(format!("{name}-{version}-installer.exe")), dir))
    };
    there.flatten().filter_map(ours).collect()
}

/// Takes them away and gives back those that are still there. Only the installer itself goes, and its folder once that is empty.
fn remove_installers(old: Vec<(PathBuf, PathBuf)>) -> Vec<(PathBuf, PathBuf)> {
    let gone = |(file, dir): &(PathBuf, PathBuf)| {
        let _ = std::fs::remove_file(file);
        std::fs::remove_dir(dir).is_ok()
    };
    old.into_iter().filter(|one| !gone(one)).collect()
}

/// At the start, which may be the one the installer itself asked for: it still runs then, so there is more than one try. What
/// was not there at the start is left alone, since it belongs to an update that is being installed now.
pub fn tidy(name: String) {
    if !cfg!(windows) {
        return;
    }
    let mut old = old_installers(&std::env::temp_dir(), &name);
    std::thread::spawn(move || {
        for _ in 0..4 {
            if old.is_empty() {
                return;
            }
            std::thread::sleep(Duration::from_secs(15));
            old = remove_installers(old);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use tauri_plugin_updater::UpdaterExt;

    /// An update server on this computer: `answer` gets each request's path and the line to write to.
    fn server(answer: impl Fn(&str, &mut TcpStream) + Send + Sync + 'static) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let answer = std::sync::Arc::new(answer);
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let (mut stream, answer) = (stream.unwrap(), std::sync::Arc::clone(&answer));
                std::thread::spawn(move || {
                    let mut said = [0u8; 4096];
                    let n = stream.read(&mut said).unwrap_or(0);
                    let said = String::from_utf8_lossy(&said[..n]).into_owned();
                    answer(said.split(' ').nth(1).unwrap_or(""), &mut stream);
                });
            }
        });
        port
    }

    fn says(stream: &mut TcpStream, status: &str, body: &str) {
        let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
    }

    fn list(version: &str, port: u16) -> String {
        let one = serde_json::json!({ "signature": "c2ln", "url": format!("http://127.0.0.1:{port}/setup.exe") });
        serde_json::json!({ "version": version, "notes": "", "pub_date": "2027-01-01T00:00:00Z", "platforms": { "windows-x86_64": one, "linux-x86_64": one } }).to_string()
    }

    /// An app of version 1.0.0 whose update server listens on `port`.
    fn app(port: u16) -> tauri::App<tauri::test::MockRuntime> {
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context.package_info_mut().version = semver::Version::new(1, 0, 0);
        let conf = serde_json::json!({ "pubkey": "", "endpoints": [format!("http://127.0.0.1:{port}/latest.json")], "dangerousInsecureTransportProtocol": true });
        context.config_mut().plugins.0.insert("updater".into(), conf);
        tauri::test::mock_builder().plugin(tauri_plugin_updater::Builder::new().build()).build(context).unwrap()
    }

    /// What `work` ends with, or nothing when it is still waiting after ten seconds.
    fn within<T: Send + 'static>(work: impl std::future::Future<Output = T> + Send + 'static) -> Option<T> {
        let (tell, told) = std::sync::mpsc::channel();
        tauri::async_runtime::spawn(async move { tell.send(work.await) });
        told.recv_timeout(Duration::from_secs(10)).ok()
    }

    fn asked(port: u16) -> Option<std::result::Result<Option<String>, ()>> {
        let updater = updater(app(port).updater_builder()).unwrap();
        within(async move { newer(&updater).await })
    }

    #[test]
    fn only_a_list_of_versions_says_whether_there_is_a_newer_one() {
        for (version, found) in [("1.0.1", Some("1.0.1")), ("1.0.0", None), ("0.9.0", None), ("1.0.0-beta.1", None), ("1.1.0-beta.1", Some("1.1.0-beta.1"))] {
            let port = server(move |_, s| says(s, "200 OK", &list(version, s.local_addr().unwrap().port())));
            assert_eq!(asked(port), Some(Ok(found.map(str::to_owned))), "{version}");
        }
        for (status, body) in [("200 OK", "<html>Sign in to this network</html>"), ("200 OK", ""), ("200 OK", "{}"), ("403 Forbidden", "no"), ("404 Not Found", ""), ("429 Too Many Requests", ""), ("500 Internal Server Error", ""), ("503 Service Unavailable", "")] {
            let port = server(move |_, s| says(s, status, body));
            assert_eq!(asked(port), Some(Err(())), "{status} {body}");
        }
    }

    #[test]
    fn an_update_leaves_no_installer_behind() {
        let temp = tempfile::tempdir().unwrap();
        let folder = |name: &str, file: &str| {
            let dir = temp.path().join(name);
            std::fs::create_dir(&dir).unwrap();
            std::fs::write(dir.join(file), "MZ").unwrap();
            dir
        };
        let old = folder("HorizonMods-0.2.0-updater-a1B2c3", "HorizonMods-0.2.0-installer.exe");
        let beta = folder("HorizonMods-0.3.0-beta.1-updater-Zz09aa", "HorizonMods-0.3.0-beta.1-installer.exe");
        let others = [
            folder("HorizonMods-0.2.0-updater-mine", "HorizonMods-0.2.0-installer.exe"),
            folder("HorizonMods-copy-updater-a1B2c3", "notes.txt"),
            folder("Other-0.2.0-updater-a1B2c3", "Other-0.2.0-installer.exe"),
            folder("HorizonMods-0.4.0-updater-a1B2c3", "something else.txt"),
        ];
        let found = old_installers(temp.path(), "HorizonMods");
        assert_eq!(found.len(), 3, "{found:?}");
        let now = folder("HorizonMods-0.5.0-updater-a1B2c3", "HorizonMods-0.5.0-installer.exe"); // an update that starts after that

        // the installer that started the launcher again is still running
        #[cfg(windows)]
        let found = {
            use std::os::windows::fs::OpenOptionsExt;
            let held = std::fs::OpenOptions::new().read(true).share_mode(1).open(old.join("HorizonMods-0.2.0-installer.exe")).unwrap();
            let left = remove_installers(found);
            assert!(old.join("HorizonMods-0.2.0-installer.exe").is_file() && !beta.exists());
            drop(held);
            left
        };
        let left = remove_installers(found);
        assert!(!old.exists() && !beta.exists());
        assert_eq!(left.len(), 1, "a folder with something else in it stays");
        assert!(others.iter().chain([&now]).all(|d| std::fs::read_dir(d).unwrap().count() == 1));
    }

    #[test]
    fn a_server_that_says_nothing_is_not_waited_for_for_ever() {
        let silent = server(|_, _| std::thread::sleep(Duration::from_secs(60)));
        assert_eq!(asked(silent), Some(Err(())));

        // the list comes, the file stands still after a few bytes
        let stuck = server(|path, s| {
            if path.ends_with("latest.json") {
                return says(s, "200 OK", &list("2.0.0", s.local_addr().unwrap().port()));
            }
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: 1000000\r\n\r\nMZ");
            std::thread::sleep(Duration::from_secs(60));
        });
        let updater = updater(app(stuck).updater_builder()).unwrap();
        let fetched = within(async move { updater.check().await.unwrap().unwrap().download(|_, _| {}, || {}).await.map(|b| b.len()).map_err(|_| ()) });
        assert_eq!(fetched, Some(Err(())));
    }
}
