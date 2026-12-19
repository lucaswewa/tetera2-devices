//! `tetera2-simulator`: a simulated camera and stage, served as teta-wot Things, for development
//! and tetera2's end-to-end tests.
//!
//! It starts the way every device server does ([`tetera2_device`]): `--managed`, as tetera2
//! starts it, or `--listen <address>`. It serves:
//!
//! - `stage` ([`stage::Stage`]): x, y and z within limits; moves take simulated time and can be
//!   cancelled;
//! - `camera` ([`camera::Camera`]): exposure, gain and a region of interest; `snap` returns a
//!   frame, the same one on every run for one seed.

mod camera;
mod png;
mod stage;

use std::process::ExitCode;

use teta_wot::server::ThingServerBuilder;
use tetera2_device::Server;

/// The simulator, as its command line and its ready line name it.
const SIMULATOR: Server = Server {
    name: env!("CARGO_PKG_NAME"),
    version: env!("CARGO_PKG_VERSION"),
};

/// The simulator's Things, each at a fresh start.
fn things(server: ThingServerBuilder) -> ThingServerBuilder {
    server
        .thing("stage", stage::Stage::default())
        .thing("camera", camera::Camera::default())
}

fn main() -> ExitCode {
    tetera2_device::run(&SIMULATOR, things)
}

#[cfg(test)]
mod served {
    //! The Things over HTTP, as a client such as `curl` uses them, in the process: no port.

    use serde_json::{Value, json};
    use teta_wot::http::axum::http::Method;
    use teta_wot::server::ThingServer;
    use teta_wot::testing::TestClient;

    use crate::png::read;

    async fn client() -> TestClient {
        let server = super::things(ThingServer::builder())
            .build()
            .expect("the Things");
        TestClient::start(server).await.expect("the server starts")
    }

    /// Invokes an action, and returns its invocation's path.
    async fn invoke(client: &TestClient, action: &str, input: Value) -> String {
        let started = client.post_json(action, Some(&input)).await;
        assert_eq!(started.status, 201, "{}", started.text());
        let id = started.json()["id"].as_str().expect("an id").to_owned();
        format!("/action_invocations/{id}")
    }

    /// Waits for `condition` on what `path` answers, and returns that answer.
    async fn once(client: &TestClient, path: &str, condition: impl Fn(&Value) -> bool) -> Value {
        loop {
            let answer = client.get(path).await.json();
            if condition(&answer) {
                return answer;
            }
            // On tokio's paused clock: a tick of the stage, which takes no real time.
            tokio::time::sleep(crate::stage::TICK).await;
        }
    }

    async fn ended(client: &TestClient, invocation: &str) -> Value {
        once(client, invocation, |it| {
            !matches!(it["status"].as_str(), Some("pending" | "running"))
        })
        .await
    }

    #[tokio::test(start_paused = true)]
    async fn a_move_ends_where_it_was_sent_and_past_the_limits_is_an_error() {
        let client = client().await;
        let moved = invoke(&client, "/stage/move_to", json!({"x": 500, "y": -250.5})).await;
        let moved = ended(&client, &moved).await;
        assert_eq!(moved["status"], "completed", "{moved}");
        let there = json!({"x": 500.0, "y": -250.5, "z": 0.0});
        assert_eq!(moved["output"], there);
        assert_eq!(client.get("/stage/position").await.json(), there);

        let refused = invoke(&client, "/stage/move_to", json!({"z": 5001})).await;
        let refused = ended(&client, &refused).await;
        assert_eq!(refused["status"], "error", "{refused}");
        assert_eq!(client.get("/stage/position").await.json(), there);
        client.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn a_move_is_cancelled_where_the_stage_is() {
        let client = client().await;
        // 40 mm at 5 mm/s: 8 s.
        let moving = invoke(&client, "/stage/move_to", json!({"x": 40_000})).await;
        once(&client, "/stage/position", |at| {
            at["x"].as_f64() > Some(1_000.0)
        })
        .await;
        assert!(client.delete(&moving).await.status.is_success());
        let cancelled = ended(&client, &moving).await;
        assert_eq!(cancelled["status"], "cancelled", "{cancelled}");
        let x = client.get("/stage/position").await.json()["x"]
            .as_f64()
            .unwrap();
        assert!((1_000.0..40_000.0).contains(&x), "{x}");
        assert_eq!(client.get("/stage/moving").await.json(), false);

        // `halt` ends a move the same way.
        let moving = invoke(&client, "/stage/move_to", json!({"x": -40_000})).await;
        once(&client, "/stage/moving", |moving| moving == &json!(true)).await;
        let halted = invoke(&client, "/stage/halt", json!({})).await;
        assert_eq!(ended(&client, &halted).await["status"], "completed");
        assert_eq!(ended(&client, &moving).await["status"], "cancelled");
        client.stop().await;
    }

    #[tokio::test(start_paused = true)]
    async fn snap_answers_a_png_of_the_region_the_same_for_one_seed() {
        let client = client().await;
        let roi = json!({"x": 32, "y": 64, "width": 48, "height": 16});
        assert!(
            client
                .put_json("/camera/roi", &roi)
                .await
                .status
                .is_success()
        );
        let off = json!({"x": 600, "y": 0, "width": 48, "height": 16});
        assert_eq!(client.put_json("/camera/roi", &off).await.status, 422);
        assert_eq!(client.get("/camera/roi").await.json(), roi);

        let mut frames = Vec::new();
        for _ in 0..2 {
            let seeded = client.put_json("/camera/seed", &json!(42)).await;
            assert!(seeded.status.is_success());
            let snapped = invoke(&client, "/camera/snap", json!({})).await;
            assert_eq!(ended(&client, &snapped).await["status"], "completed");
            let output = client.get(&format!("{snapped}/output")).await;
            assert_eq!(output.header("content-type"), Some("image/png"));
            let (width, height, pixels) = read::gray16(&output.body);
            assert_eq!((width, height), (48, 16));
            frames.push(pixels);
        }
        assert_eq!(frames[0], frames[1]);
        assert_eq!(client.get("/camera/frames").await.json(), 1);

        let reset = client.post_json("/camera/roi/reset", None).await;
        assert!(reset.status.is_success(), "{}", reset.text());
        let full = json!({"x": 0, "y": 0, "width": 640, "height": 480});
        assert_eq!(client.get("/camera/roi").await.json(), full);
        client.stop().await;
    }

    /// RUSTSEC-2026-0650's payload: JSON nested past serde_json's limit of 128 through
    /// `RawValue`, which serde_json before 1.0.157 parsed until the stack overflowed.
    fn nested_past_the_limit(layers: usize) -> String {
        let mut nested = "1".to_owned();
        for _ in 0..layers {
            let text = format!("{}{nested}{}", "[".repeat(120), "]".repeat(120))
                .replace('\\', "\\u005c")
                .replace('"', "\\u0022");
            nested = format!(r#"{{"$serde_json::private::RawValue":"{text}"}}"#);
        }
        nested
    }

    #[tokio::test]
    async fn json_nested_past_the_limit_is_refused_and_the_server_carries_on() {
        let client = client().await;
        let body = format!(r#"{{"x": {}}}"#, nested_past_the_limit(400));
        let refused = client
            .request(
                Method::POST,
                "/stage/move_to",
                &[("content-type", "application/json")],
                Some(body.into_bytes()),
            )
            .await;
        assert!(refused.status.is_client_error(), "{}", refused.status);
        assert!(client.get("/stage/position").await.status.is_success());
        client.stop().await;
    }
}
