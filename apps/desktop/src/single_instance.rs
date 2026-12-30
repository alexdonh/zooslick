//! One running app per data folder. On Windows and Linux the system starts a second process
//! for a sign-in link; it hands the link to the first one and ends.

use std::{
    fs::{self, File, TryLockError},
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::Path,
    thread,
    time::Duration,
};

use async_channel::Sender;

/// Says where the first process listens, and the password for it: other users of this
/// computer can reach the port, but not read the file.
const FILE: &str = "instance";
const TIMEOUT: Duration = Duration::from_secs(2);

/// True for the first process. From then on `opened` gets the links of later ones; an empty
/// list means that the person just started the app again.
pub fn claim(dir: &Path, links: &[String], opened: Sender<Vec<String>>) -> io::Result<bool> {
    let lock = File::create(dir.join("lock"))?;
    match lock.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => return hand_over(dir, links).map(|()| false),
        Err(TryLockError::Error(e)) => return Err(e),
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let mut password = [0; 16];
    getrandom::fill(&mut password).map_err(io::Error::other)?;
    let password: String = password.iter().map(|b| format!("{b:02x}")).collect();
    write_private(dir, &format!("{}\n{password}\n", listener.local_addr()?))?;
    thread::spawn(move || {
        let _lock = lock; // held until the process ends
        for stream in listener.incoming().flatten() {
            if let Ok(Some(links)) = receive(stream, &password) {
                let _ = opened.try_send(links);
            }
        }
    });
    Ok(true)
}

fn write_private(dir: &Path, content: &str) -> io::Result<()> {
    let path = dir.join(FILE);
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    // a new file, because an old one keeps its permissions
    let temporary = dir.join("instance.new");
    let _ = fs::remove_file(&temporary);
    options.open(&temporary)?.write_all(content.as_bytes())?;
    fs::rename(temporary, path)
}

fn receive(mut stream: TcpStream, password: &str) -> io::Result<Option<Vec<String>>> {
    stream.set_read_timeout(Some(TIMEOUT))?;
    let mut lines = BufReader::new((&stream).take(64 * 1024)).lines();
    if lines.next().transpose()?.as_deref() != Some(password) {
        return Ok(None);
    }
    let links = lines
        .take_while(|line| !matches!(line.as_deref(), Ok("")))
        .collect::<io::Result<_>>()?;
    stream.write_all(b"ok\n")?;
    Ok(Some(links))
}

fn hand_over(dir: &Path, links: &[String]) -> io::Result<()> {
    let mut result = Ok(());
    // the first process may still be starting
    for _ in 0..20 {
        result = try_hand_over(dir, links);
        if result.is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(100));
    }
    result
}

fn try_hand_over(dir: &Path, links: &[String]) -> io::Result<()> {
    let file = fs::read_to_string(dir.join(FILE))?;
    let (address, password) = file
        .trim()
        .split_once('\n')
        .ok_or(io::ErrorKind::InvalidData)?;
    let mut stream = TcpStream::connect(address)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    let mut message = format!("{password}\n");
    for link in links {
        message += &format!("{}\n", link.replace('\n', ""));
    }
    stream.write_all(format!("{message}\n").as_bytes())?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer)?;
    match answer.as_str() {
        "ok\n" => Ok(()),
        _ => Err(io::ErrorKind::ConnectionRefused.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_start_hands_its_links_over() {
        let dir = std::env::temp_dir().join(format!("zooslack-instance-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        // left behind by a crash
        fs::write(dir.join(FILE), "127.0.0.1:1\nold\n").unwrap();
        let (opened, receiver) = async_channel::unbounded();
        assert!(claim(&dir, &[], opened.clone()).unwrap());

        let links = ["zulip://login?a=b".to_string()];
        assert!(!claim(&dir, &links, opened.clone()).unwrap());
        assert_eq!(receiver.recv_blocking().unwrap(), links);
        assert!(!claim(&dir, &[], opened).unwrap());
        assert!(receiver.recv_blocking().unwrap().is_empty());

        // someone who does not know the password
        let file = fs::read_to_string(dir.join(FILE)).unwrap();
        let mut stream = TcpStream::connect(file.lines().next().unwrap()).unwrap();
        stream.write_all(b"guess\nzulip://login\n\n").unwrap();
        let mut answer = String::new();
        let _ = stream.read_to_string(&mut answer);
        assert_eq!(answer, "");
        assert!(receiver.try_recv().is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
