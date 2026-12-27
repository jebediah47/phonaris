//! Synthetic loopback receiver for scripts/demo. Never reads Soloist data.
use async_tungstenite::tungstenite::{Message, WebSocket, accept};
use serde_json::{Value, json};
use std::{
    env, fs,
    net::{TcpListener, TcpStream},
    thread,
    time::Duration,
};

fn item(key: &str) -> Value {
    let (title, artist, album) = match key {
        "Daybreak" => ("Daybreak", "North Quay Trio", "First Light"),
        "LongWayHome" => (
            "Long Way Home Through the City After Midnight",
            "The Night Shift",
            "After Hours",
        ),
        "HarborLights" => ("Harbor Lights", "Mira Vale", "Tidal Lines"),
        "QuietSignal" => ("Quiet Signal", "Mira Vale", "Tidal Lines"),
        _ => ("Orbit", "North Quay Trio", "Soundings"),
    };
    let covers = match key {
        "Orbit" => json!([
            {"size":"small","url":"https://i.scdn.co/image/demoThumbnail"},
            {"size":"xlarge","url":"https://i.scdn.co/image/demoSoundings"}
        ]),
        "Daybreak" => json!([{"size":"xlarge","url":"https://i.scdn.co/image/demoDaybreak"}]),
        _ => Value::Null,
    };
    json!({"uri":format!("spotify:track:{key}"),"decorations":{
        "identity":{"name":title},
        "visual_identity":{"cover":covers},
        "creators":[{"entity":{"decorations":{"identity":{"name":artist}}}}],
        "parent":{"entity":{"uri":format!("spotify:album:{key}"),"decorations":{"identity":{"name":album}}}},
        "playback":{"duration_ms":360000}
    }})
}

fn serve(
    mut ws: WebSocket<TcpStream>,
    pair: bool,
    name: &str,
    mut volume: u64,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut title = "Orbit";
    let mut status = if env::var_os("PHONARIS_DEMO_ARTWORK").is_some() {
        "paused"
    } else {
        "playing"
    };
    let mut position = 258000;
    let send = |ws: &mut WebSocket<TcpStream>, event: Value| {
        ws.send(Message::Text(event.to_string().into()))
    };
    if pair {
        send(&mut ws, json!({"type":"auth_state","logged_in":false}))?;
        thread::sleep(Duration::from_secs(2));
    }
    send(
        &mut ws,
        json!({"type":"auth_state","logged_in":true,"is_active":true,"device_name":name}),
    )?;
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
                "context":{"uri":"spotify:playlist:demo0","decorations":{"identity":{"name":"Night Drive"}}},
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
                        title = match uri.rsplit(':').next() {
                            Some("Daybreak") => "Daybreak",
                            Some("LongWayHome") => "LongWayHome",
                            Some("HarborLights") => "HarborLights",
                            Some("QuietSignal") => "QuietSignal",
                            _ => "Orbit",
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
    let mut args = env::args().skip(1);
    let name = args.next().unwrap_or_else(|| "Phonaris Demo".into());
    let initial_volume = args
        .next()
        .map(|value| value.parse())
        .transpose()
        .map_err(std::io::Error::other)?
        .unwrap_or(65);
    env::set_current_dir(env::var_os("PHONARIS_DEMO").expect("use scripts/demo"))?;
    let listener = TcpListener::bind("127.0.0.1:0")?;
    fs::write("ws.addr", "127.0.0.1")?;
    fs::write("ws.port", listener.local_addr()?.port().to_string())?;
    fs::write("pid", std::process::id().to_string())?;
    let mut pair = fs::exists("setup")?;
    for stream in listener.incoming() {
        if let Ok(ws) = accept(stream?) {
            let _ = serve(ws, pair, &name, initial_volume);
            pair = false;
        }
    }
    Ok(())
}
