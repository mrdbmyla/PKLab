use pklab_data::pyjson::dumps;
use serde_json::{json, Value};
use std::io;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};

const CLIENT: &str = "1581768379394564228";
const LARGEST: u32 = 1_048_576;
const AGAIN: Duration = Duration::from_secs(8);
const ANSWER: Duration = Duration::from_secs(5);

fn activity() -> Value {
    json!({
        "type": 0,
        "details": "Multi-tools Pokémon",
        "state": "www.pklab.fr",
        "buttons": [{"label": "Visitez le site", "url": "https://www.pklab.fr/"}],
        "assets": {"large_image": "pklab", "large_text": "PKLab"},
    })
}

#[cfg(windows)]
async fn connect() -> Option<tokio::net::windows::named_pipe::NamedPipeClient> {
    (0..10).find_map(|index| {
        tokio::net::windows::named_pipe::ClientOptions::new()
            .open(format!(r"\\.\pipe\discord-ipc-{index}"))
            .ok()
    })
}

#[cfg(not(windows))]
fn runtime_roots(runtime: &std::path::Path) -> [std::path::PathBuf; 3] {
    [
        runtime.join("app/com.discordapp.Discord"),
        runtime.join("snap.discord"),
        runtime.join(".flatpak/dev.vencord.Vesktop/xdg-run"),
    ]
}

#[cfg(not(windows))]
async fn connect() -> Option<tokio::net::UnixStream> {
    use std::path::PathBuf;
    let names = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"];
    let mut roots: Vec<PathBuf> = names
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .collect();
    if let Some(runtime) = std::env::var_os("XDG_RUNTIME_DIR") {
        roots.extend(runtime_roots(&PathBuf::from(runtime)));
    }
    roots.push("/tmp".into());
    for root in roots {
        for index in 0..10 {
            let path = root.join(format!("discord-ipc-{index}"));
            if let Ok(stream) = tokio::net::UnixStream::connect(path).await {
                return Some(stream);
            }
        }
    }
    None
}

async fn send(to: &mut (impl AsyncWrite + Unpin), code: u32, body: &[u8]) -> io::Result<()> {
    let size = u32::try_from(body.len()).map_err(io::Error::other)?;
    let mut packet = code.to_le_bytes().to_vec();
    packet.extend(size.to_le_bytes());
    packet.extend(body);
    to.write_all(&packet).await?;
    to.flush().await
}

async fn show(to: &mut (impl AsyncWrite + Unpin), activity: Value, turn: u64) -> io::Result<()> {
    let nonce = format!("{:x}-{turn:x}", std::process::id());
    let message = json!({
        "cmd": "SET_ACTIVITY",
        "args": {"pid": std::process::id(), "activity": activity},
        "nonce": nonce,
    });
    send(to, 1, dumps(&message).as_bytes()).await
}

async fn receive(from: &mut (impl AsyncRead + AsyncWrite + Unpin)) -> io::Result<Value> {
    loop {
        let code = from.read_u32_le().await?;
        let size = from.read_u32_le().await?;
        if size > LARGEST || code == 2 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        let mut body = vec![0; size as usize];
        from.read_exact(&mut body).await?;
        match code {
            3 => send(from, 4, &body).await?,
            1 => {
                let message: Value = serde_json::from_slice(&body)?;
                if !message.is_object() || message.get("evt") == Some(&json!("ERROR")) {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                return Ok(message);
            }
            _ => {}
        }
    }
}

async fn talk(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    stop: &Notify,
) -> io::Result<bool> {
    let hello = dumps(&json!({"v": 1, "client_id": CLIENT}));
    send(stream, 0, hello.as_bytes()).await?;
    let ready = async {
        while receive(stream).await?.get("evt") != Some(&json!("READY")) {}
        Ok::<_, io::Error>(())
    };
    timeout(ANSWER, ready).await.map_err(io::Error::other)??;
    show(stream, activity(), 1).await?;
    let stopped = tokio::select! {
        () = stop.notified() => true,
        () = async { while receive(stream).await.is_ok() {} } => false,
    };
    if stopped {
        show(stream, Value::Null, 2).await?;
    }
    Ok(stopped)
}

pub async fn run(stop: Arc<Notify>) {
    loop {
        if let Some(mut stream) = connect().await {
            if talk(&mut stream, &stop).await.unwrap_or(false) {
                return;
            }
        }
        tokio::select! {
            () = stop.notified() => return,
            () = sleep(AGAIN) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(windows))]
    #[test]
    fn linux_socket_roots_include_sandboxed_discord_clients() {
        let runtime = std::path::Path::new("/run/user/1000");
        assert_eq!(
            runtime_roots(runtime),
            [
                runtime.join("app/com.discordapp.Discord"),
                runtime.join("snap.discord"),
                runtime.join(".flatpak/dev.vencord.Vesktop/xdg-run"),
            ]
        );
    }

    async fn frame(peer: &mut tokio::io::DuplexStream) -> (u32, Value) {
        let code = peer.read_u32_le().await.expect("code");
        let size = peer.read_u32_le().await.expect("taille");
        let mut body = vec![0; size as usize];
        peer.read_exact(&mut body).await.expect("corps");
        (code, serde_json::from_slice(&body).expect("json"))
    }

    #[tokio::test]
    async fn the_activity_is_shown_then_cleared() {
        let (mut own, mut peer) = tokio::io::duplex(4096);
        let stop = Arc::new(Notify::new());
        let ending = Arc::clone(&stop);
        let talking = tokio::spawn(async move { talk(&mut own, &ending).await });
        let (code, hello) = frame(&mut peer).await;
        assert_eq!((code, &hello["client_id"]), (0, &json!(CLIENT)));
        send(&mut peer, 3, br#"{"ping":1}"#).await.expect("ping");
        assert_eq!(frame(&mut peer).await, (4, json!({"ping": 1})));
        send(&mut peer, 1, br#"{"evt":"READY"}"#)
            .await
            .expect("prêt");
        let (_, shown) = frame(&mut peer).await;
        assert_eq!(shown["args"]["activity"], activity());
        stop.notify_one();
        let (_, cleared) = frame(&mut peer).await;
        assert_eq!(cleared["args"]["activity"], Value::Null);
        assert!(talking.await.expect("fin").expect("envoi"));
    }

    #[tokio::test]
    async fn an_oversized_frame_ends_the_talk() {
        let (mut own, mut peer) = tokio::io::duplex(64);
        peer.write_all(&[1, 0, 0, 0, 0xFF, 0xFF, 0xFF, 0x7F])
            .await
            .expect("envoi");
        assert!(receive(&mut own).await.is_err());
    }
}
