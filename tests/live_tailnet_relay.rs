//! Reaching tailnet hosts through the local server, against a real Rex server named by
//! REXIA_TEST_SERVER: the server takes rexia's request, in whichever protocol it speaks,
//! and answers it. Built-in Tailscale
//! is off on a test server, so the answer is a refusal, with the server's reason.
use rexia::rex::{
    endpoint::Endpoint,
    tailnet_relay::{self, Relay},
};

mod common;

#[test]
fn the_server_answers_a_tailnet_dial() {
    let Some(address) = common::server() else {
        return;
    };
    let Ok(Endpoint::Unix(socket)) = Endpoint::parse(&address) else {
        println!("skipped: the server isn't on a Unix socket");
        return;
    };
    let relay = Relay {
        socket,
        suffix: None,
    };
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let error = runtime
        .block_on(tailnet_relay::dial(&relay, "studio.tail1234.ts.net", 443))
        .expect_err("a test server can't reach the tailnet")
        .to_string();
    println!("{error}");
    if error.contains("HTTP 404") {
        println!("skipped: this server is too old to reach tailnet hosts");
        return;
    }
    assert!(
        error.contains("studio.tail1234.ts.net:443") && error.contains("add the host first"),
        "the server's own reason: {error}"
    );
}
