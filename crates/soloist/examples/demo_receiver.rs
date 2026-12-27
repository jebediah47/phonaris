//! Synthetic loopback receiver for scripts/demo. Never reads Soloist data.
use async_tungstenite::tungstenite::{Message, WebSocket, accept};
use serde_json::{Value, json};
use std::{
    env, fs,
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};

fn item(title: &str) -> Value {
    let covers = match title {
        "Orbit" => json!([
            {"size":"small","url":"https://i.scdn.co/image/demoThumbnail"},
            {"size":"xlarge","url":"https://i.scdn.co/image/demoSoundings"}
        ]),
        "Daybreak" => json!([{"size":"xlarge","url":"https://i.scdn.co/image/demoDaybreak"}]),
        _ => Value::Null,
    };
    json!({"uri":format!("spotify:track:{title}"),"decorations":{
        "identity":{"name":title},
        "visual_identity":{"cover":covers},
        "creators":[{"entity":{"decorations":{"identity":{"name":"North Quay Trio"}}}}],
        "parent":{"entity":{"decorations":{"identity":{"name":"Soundings"}}}},
        "playback":{"duration_ms":360000}
    }})
}

fn serve(mut ws: WebSocket<TcpStream>, pair: bool) -> Result<(), Box<dyn std::error::Error>> {
    let mut title = "Orbit";
    let mut status = if env::var_os("PHONARIS_DEMO_ARTWORK").is_some() {
        "paused"
    } else {
        "playing"
    };
    let mut volume = 65;
    let mut position = 258000;
    let send = |ws: &mut WebSocket<TcpStream>, event: Value| {
        ws.send(Message::Text(event.to_string().into()))
    };
    if pair {
        send(&mut ws, json!({"type":"auth_state","logged_in":false}))?;
        thread::sleep(Duration::from_secs(2));
    }
    send(&mut ws, json!({"type":"auth_state","logged_in":true}))?;
    loop {
        let quality = if title == "Orbit" {
            json!({"tier":"very_high"})
        } else {
            json!({"tier":"lossless","source_bit_depth":24})
        };
        send(
            &mut ws,
            json!({
                "type":"playback_state","status":status,"volume":volume,
                "audio_quality":quality,
                "context":{"uri":"spotify:playlist:demo","decorations":{"identity":{"name":"Night Drive"}}},
                "position":{"position_ms":position},"item":item(title)
            }),
        )?;
        loop {
            let frame = ws.read()?;
            let request: Value = serde_json::from_str(frame.to_text()?)?;
            let command = &request["command"];
            match command.as_str() {
                Some("get_state") => break,
                Some("get_queue") => {
                    let (side, other) = if title == "Orbit" {
                        ("upcoming", "Daybreak")
                    } else {
                        ("previous", "Orbit")
                    };
                    send(
                        &mut ws,
                        json!({"type":"queue_changed",side:[{"item":item(other)}]}),
                    )?;
                    continue;
                }
                Some("skip_next") => {
                    title = "Daybreak";
                    position = 0;
                }
                Some("skip_prev") => {
                    title = "Orbit";
                    position = 0;
                }
                Some("seek") => {
                    position = request["position_ms"].as_u64().ok_or("missing position")?
                }
                Some("set_volume") => {
                    volume = request["volume"].as_u64().ok_or("missing volume")?
                }
                Some("pause") => status = "paused",
                Some("play") => {
                    status = "playing";
                    if let Some(uri) = request["uri"].as_str() {
                        title = if uri.ends_with("Daybreak") {
                            "Daybreak"
                        } else {
                            "Orbit"
                        };
                        position = 0;
                    }
                }
                _ => return Err("unexpected command".into()),
            }
            send(&mut ws, json!({"type":"command_result","command":command}))?;
        }
    }
}

fn main() -> std::io::Result<()> {
    env::set_current_dir(env::var_os("PHONARIS_DEMO").expect("use scripts/demo"))?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    fs::write("ws.addr", "127.0.0.1")?;
    fs::write("ws.port", listener.local_addr()?.port().to_string())?;
    fs::write("pid", std::process::id().to_string())?;
    let mut pair = fs::exists("setup")?;
    for stream in listener.incoming() {
        if let Ok(ws) = accept(stream?) {
            let _ = serve(ws, pair);
            pair = false;
        }
    }
    Ok(())
}
