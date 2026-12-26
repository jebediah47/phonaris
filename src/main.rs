use gpui::{
    App, Bounds, Context, Window, WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};
use soloist::{Control, Playback};

struct Player {
    playback: Option<Result<Playback, soloist::Error>>,
    session: Option<soloist::Session>,
}

impl Player {
    fn request(&mut self, control: Option<Control>, cx: &mut Context<Self>) {
        let Some(mut session) = self.session.take() else {
            return;
        };
        cx.notify();
        let response = cx.background_spawn(async move {
            let result = session.playback(control).await;
            (session, result)
        });
        cx.spawn(async move |this, cx| {
            let (session, playback) = response.await;
            this.update(cx, |player, cx| {
                player.playback = Some(playback);
                player.session = Some(session);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn button(
        &self,
        label: &'static str,
        action: Option<Control>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let primary = matches!(action, Some(Control::Play | Control::Pause));
        div()
            .id(label)
            .px_4()
            .py_2()
            .rounded_full()
            .text_sm()
            .bg(rgb(if primary { 0xbaf685 } else { 0x303431 }))
            .text_color(rgb(if primary { 0x122510 } else { 0xf2f5f2 }))
            .when(self.session.is_none(), |button| button.opacity(0.55))
            .when(self.session.is_some(), |button| {
                button
                    .cursor_pointer()
                    .hover(|style| style.opacity(0.8))
                    .on_click(cx.listener(move |player, _, _, cx| player.request(action, cx)))
            })
            .child(label)
    }
}

impl Render for Player {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (status, title) = match &self.playback {
            None => ("Connecting", "Spotify Soloist".to_owned()),
            Some(Err(error)) => ("Unavailable", error.to_string()),
            Some(Ok(state)) => (
                state.status.as_str(),
                state
                    .track
                    .title
                    .clone()
                    .unwrap_or_else(|| "No track selected".into()),
            ),
        };
        let toggle = if status == "playing" {
            ("Pause", Control::Pause)
        } else {
            ("Play", Control::Play)
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_between()
            .p_6()
            .bg(rgb(0x151816))
            .text_color(rgb(0xf5f7f5))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(0xbaf685))
                    .child(format!("SOLOIST   /   {}", status.to_uppercase())),
            )
            .child(div().text_xl().truncate().child(title))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .when(matches!(self.playback, Some(Ok(_))), |row| {
                        row.child(self.button("Previous", Some(Control::Previous), cx))
                            .child(self.button(toggle.0, Some(toggle.1), cx))
                            .child(self.button("Next", Some(Control::Next), cx))
                    })
                    .child(self.button(
                        if self.session.is_none() {
                            "Checking…"
                        } else {
                            "Refresh"
                        },
                        None,
                        cx,
                    )),
            )
    }
}

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        let dimensions = size(px(560.), px(220.));
        let bounds = Bounds::centered(None, dimensions, cx);
        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(dimensions),
                ..Default::default()
            },
            |window, cx| {
                window.set_window_title("Phonaris");
                cx.new(|cx| {
                    let mut player = Player {
                        session: Some(soloist::Session::default()),
                        playback: None,
                    };
                    player.request(None, cx);
                    player
                })
            },
        )
        .detach_and_log_err(cx);
        cx.activate(true);
    });
}
