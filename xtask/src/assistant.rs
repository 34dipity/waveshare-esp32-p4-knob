use device_core::{
    binding::{Action, Layer, Name, Profile, Trigger},
    mqtt::{EventType, Status, UNAVAILABLE},
};
use device_preview::board::{Bench, MqttStep, Rig, Turn};
use device_runtime::ports::Delivery;
use device_sockets::broker_wire::{self, Connect, Packet};
use serde_json::{Value, json};
use std::{
    fs,
    io::{self, Read, Write},
    net::{Shutdown, TcpStream},
    path::Path,
    process::Command,
    thread,
    time::{Duration, Instant},
};
use xtask::http;

const BROKER_IMAGE: &str =
    "eclipse-mosquitto@sha256:fa12172a051310efe5bcb7a6a11b77bd5faacb82cbacd7742aa758bf024fd8e4";
const ASSISTANT_IMAGE: &str = "ghcr.io/home-assistant/home-assistant@sha256:493a07e8f6530fc640223f4a0a5248f20a61ca2f718bb1d31efbf08a2c5ea28f";
const NETWORK: &str = "knob-session";
const BROKER_NAME: &str = "knob-session-broker";
const ASSISTANT_NAME: &str = "knob-session-assistant";
const BROKER_ADDRESS: &str = "127.0.0.1:18830";
const ASSISTANT_ADDRESS: &str = "127.0.0.1:18123";
const CLIENT_ID: &str = "http://127.0.0.1:18123/";
const DIRECTORY: &str = "target/assistant-session";
const KNOB_USER: &str = "knob";
const KNOB_PASSWORD: &str = "synthetic-knob-pass";
const ASSISTANT_USER: &str = "assistant";
const ASSISTANT_PASSWORD: &str = "synthetic-assistant-pass";
const FIRST_USER: &str = "session";
const FIRST_PASSWORD: &str = "synthetic-session-pass";
const CLOCKWISE_DETENTS: usize = 3;

const CONFIGURATION: &str = "\
homeassistant:
  name: Knob session
  unit_system: metric
  time_zone: UTC
  latitude: 0
  longitude: 0
  elevation: 0
frontend:
counter:
  dial_clockwise:
    initial: 0
    step: 1
automation: !include automations.yaml
";

const BROKER_CONFIGURATION: &str = "\
listener 1883
allow_anonymous false
password_file /mosquitto/config/passwd
";

fn lights() -> io::Result<Profile> {
    let name = |text| Name::new(text).ok_or_else(|| io::Error::other("a valid name"));
    let layer = Layer::new(name("Lights")?)
        .bind(Trigger::Clockwise, Action::Assistant(EventType::Clockwise))
        .bind(
            Trigger::Counterclockwise,
            Action::Assistant(EventType::Counterclockwise),
        )
        .bind(Trigger::Tap, Action::Assistant(EventType::Tap));
    Profile::new(name("Lights")?, &[layer], &[], 0)
        .map_err(|fault| io::Error::other(format!("the session profile: {fault:?}")))
}

fn docker(arguments: &[&str]) -> io::Result<String> {
    let output = Command::new("docker").args(arguments).output()?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(io::Error::other(format!(
            "docker {}: {}",
            arguments.first().copied().unwrap_or_default(),
            String::from_utf8_lossy(&output.stderr).trim()
        )))
    }
}

struct Containers;

impl Drop for Containers {
    fn drop(&mut self) {
        for name in [ASSISTANT_NAME, BROKER_NAME] {
            let _ = docker(&["rm", "-f", name]);
        }
        let _ = docker(&["network", "rm", NETWORK]);
    }
}

fn prepare(root: &Path) -> io::Result<()> {
    let broker = root.join("broker");
    let assistant = root.join("assistant");
    if root.exists() {
        fs::remove_dir_all(root)?;
    }
    fs::create_dir_all(&broker)?;
    fs::create_dir_all(&assistant)?;
    fs::write(broker.join("mosquitto.conf"), BROKER_CONFIGURATION)?;
    fs::write(broker.join("passwd"), "")?;
    fs::write(assistant.join("configuration.yaml"), CONFIGURATION)?;
    fs::write(assistant.join("automations.yaml"), "[]\n")?;
    let mount = format!("{}:/mosquitto/config", fs::canonicalize(&broker)?.display());
    for (user, password) in [
        (KNOB_USER, KNOB_PASSWORD),
        (ASSISTANT_USER, ASSISTANT_PASSWORD),
    ] {
        docker(&[
            "run",
            "--rm",
            "-v",
            &mount,
            "--entrypoint",
            "mosquitto_passwd",
            BROKER_IMAGE,
            "-b",
            "/mosquitto/config/passwd",
            user,
            password,
        ])?;
    }
    Ok(())
}

fn start(root: &Path) -> io::Result<Containers> {
    let containers = Containers;
    docker(&["network", "create", NETWORK])?;
    let broker = format!(
        "{}:/mosquitto/config",
        fs::canonicalize(root.join("broker"))?.display()
    );
    let assistant = format!(
        "{}:/config",
        fs::canonicalize(root.join("assistant"))?.display()
    );
    docker(&[
        "run",
        "-d",
        "--name",
        BROKER_NAME,
        "--network",
        NETWORK,
        "-p",
        "127.0.0.1:18830:1883",
        "-v",
        &broker,
        BROKER_IMAGE,
    ])?;
    docker(&[
        "run",
        "-d",
        "--name",
        ASSISTANT_NAME,
        "--network",
        NETWORK,
        "-p",
        "127.0.0.1:18123:8123",
        "-v",
        &assistant,
        ASSISTANT_IMAGE,
    ])?;
    Ok(containers)
}

fn call(
    method: &str,
    path: &str,
    token: Option<&str>,
    content: Option<(&str, &[u8])>,
) -> io::Result<http::Answer> {
    let mut stream = TcpStream::connect(ASSISTANT_ADDRESS)?;
    stream.set_read_timeout(Some(Duration::from_secs(60)))?;
    stream.write_all(&http::request(
        method,
        ASSISTANT_ADDRESS,
        path,
        token,
        content,
    ))?;
    let mut bytes = Vec::new();
    stream.read_to_end(&mut bytes)?;
    http::answer(&bytes).ok_or_else(|| io::Error::other(format!("no whole answer to {path}")))
}

fn json_call(path: &str, token: Option<&str>, body: &Value) -> io::Result<Value> {
    let text = body.to_string();
    let answer = call(
        "POST",
        path,
        token,
        Some(("application/json", text.as_bytes())),
    )?;
    if !(200..300).contains(&answer.status) {
        return Err(io::Error::other(format!(
            "{path} answered {}: {}",
            answer.status,
            String::from_utf8_lossy(&answer.body)
        )));
    }
    serde_json::from_slice(&answer.body).map_err(io::Error::other)
}

fn read_json(path: &str, token: &str) -> io::Result<Option<Value>> {
    let answer = call("GET", path, Some(token), None)?;
    match answer.status {
        200 => serde_json::from_slice(&answer.body)
            .map(Some)
            .map_err(io::Error::other),
        404 => Ok(None),
        status => Err(io::Error::other(format!("{path} answered {status}"))),
    }
}

fn onboard() -> io::Result<String> {
    let deadline = Instant::now() + Duration::from_secs(240);
    loop {
        if let Ok(answer) = call("GET", "/api/onboarding", None, None)
            && answer.status == 200
        {
            break;
        }
        if Instant::now() > deadline {
            return Err(io::Error::other("Home Assistant never answered"));
        }
        thread::sleep(Duration::from_secs(2));
    }
    let made = json_call(
        "/api/onboarding/users",
        None,
        &json!({
            "client_id": CLIENT_ID,
            "name": "Session",
            "username": FIRST_USER,
            "password": FIRST_PASSWORD,
            "language": "en",
        }),
    )?;
    let code = made["auth_code"]
        .as_str()
        .ok_or_else(|| io::Error::other("the onboarding gave no code"))?;
    let form = format!(
        "grant_type=authorization_code&code={code}&client_id=http%3A%2F%2F127.0.0.1%3A18123%2F"
    );
    let answer = call(
        "POST",
        "/auth/token",
        None,
        Some(("application/x-www-form-urlencoded", form.as_bytes())),
    )?;
    let tokens: Value = serde_json::from_slice(&answer.body).map_err(io::Error::other)?;
    let token = tokens["access_token"]
        .as_str()
        .ok_or_else(|| io::Error::other(format!("no token: {}", answer.status)))?
        .to_owned();
    for step in ["/api/onboarding/core_config", "/api/onboarding/analytics"] {
        json_call(step, Some(&token), &json!({}))?;
    }
    Ok(token)
}

fn add_broker(token: &str) -> io::Result<()> {
    let flow = json_call(
        "/api/config/config_entries/flow",
        Some(token),
        &json!({ "handler": "mqtt", "show_advanced_options": false }),
    )?;
    let identifier = flow["flow_id"]
        .as_str()
        .ok_or_else(|| io::Error::other(format!("no flow: {flow}")))?;
    let done = json_call(
        &format!("/api/config/config_entries/flow/{identifier}"),
        Some(token),
        &json!({
            "broker": BROKER_NAME,
            "port": 1883,
            "username": ASSISTANT_USER,
            "password": ASSISTANT_PASSWORD,
            "other_settings": {
                "set_client_cert": false,
                "set_ca_cert": "off",
                "transport": "tcp",
            },
        }),
    )?;
    if done["type"] == "create_entry" {
        Ok(())
    } else {
        Err(io::Error::other(format!("the broker flow ended as {done}")))
    }
}

struct Relay {
    stream: Option<TcpStream>,
    pending: Vec<u8>,
    seen: usize,
    identifier: u16,
    pinged: Instant,
    status: String,
}

impl Relay {
    fn new() -> Self {
        Self {
            stream: None,
            pending: Vec::new(),
            seen: 0,
            identifier: 0,
            pinged: Instant::now(),
            status: String::new(),
        }
    }

    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self.stream.as_mut() {
            Some(stream) => stream.write_all(bytes),
            None => Ok(()),
        }
    }

    fn forward(&mut self, bench: &Bench<'_>, rig: &Rig) -> io::Result<()> {
        let steps: Vec<MqttStep> = bench.mqtt.get(self.seen..).unwrap_or_default().to_vec();
        self.seen = bench.mqtt.len();
        for step in steps {
            match step {
                MqttStep::Started { .. } => {
                    let started = rig
                        .broker
                        .started_with()
                        .ok_or_else(|| io::Error::other("a start without its fields"))?;
                    let mut stream = TcpStream::connect((started.host.as_str(), started.port))?;
                    stream.write_all(&broker_wire::connect(&Connect {
                        client: &started.client,
                        will_topic: &started.will,
                        will_payload: UNAVAILABLE.as_bytes(),
                        user: started.user.as_deref(),
                        password: started.password.as_deref(),
                        keep_alive: 60,
                    }))?;
                    stream.set_nonblocking(true)?;
                    self.stream = Some(stream);
                    self.status = started.status;
                    self.pinged = Instant::now();
                }
                MqttStep::Published {
                    topic,
                    payload,
                    delivery,
                    retain,
                } => {
                    let once = match delivery {
                        Delivery::AtMostOnce => None,
                        Delivery::AtLeastOnce => {
                            self.identifier = self.identifier.wrapping_add(1).max(1);
                            Some(self.identifier)
                        }
                    };
                    self.send(&broker_wire::publish(
                        &topic,
                        payload.as_bytes(),
                        once,
                        retain,
                    ))?;
                }
                MqttStep::Stopped => {
                    self.send(&broker_wire::DISCONNECT)?;
                    self.stream = None;
                }
                MqttStep::Connected | MqttStep::Disconnected => {}
            }
        }
        Ok(())
    }

    fn hear(&mut self, rig: &Rig) -> io::Result<()> {
        let mut closed = false;
        if let Some(stream) = self.stream.as_mut() {
            let mut chunk = [0; 1024];
            loop {
                match stream.read(&mut chunk) {
                    Ok(0) => {
                        closed = true;
                        break;
                    }
                    Ok(count) => self.pending.extend(chunk.get(..count).unwrap_or_default()),
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    Err(error) => return Err(error),
                }
            }
        }
        while let Some((packet, taken)) = broker_wire::next(&self.pending) {
            self.pending.drain(..taken);
            match packet {
                Packet::ConnectAnswer { code: 0 } => {
                    let status = self.status.clone();
                    self.send(&broker_wire::subscribe(1, &status))?;
                    rig.broker.set_reachable(true);
                }
                Packet::ConnectAnswer { code } => {
                    return Err(io::Error::other(format!(
                        "the broker refused the knob: {code}"
                    )));
                }
                Packet::Message {
                    topic,
                    payload,
                    once,
                } => {
                    if let Some(identifier) = once {
                        self.send(&broker_wire::acknowledge(identifier))?;
                    }
                    if topic == self.status
                        && let Some(status) = Status::parse(&payload)
                    {
                        rig.broker.publish_status(status);
                    }
                }
                Packet::Invalid => return Err(io::Error::other("invalid broker packet")),
                Packet::Acknowledged(_) | Packet::Subscription { .. } | Packet::Pong => {}
            }
        }
        if closed {
            self.stream = None;
            rig.broker.set_reachable(false);
        }
        if self.stream.is_some() && self.pinged.elapsed() > Duration::from_secs(20) {
            self.pinged = Instant::now();
            self.send(&broker_wire::PING)?;
        }
        Ok(())
    }

    fn drop_connection(&mut self) {
        if let Some(stream) = self.stream.take() {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

fn pump(relay: &mut Relay, bench: &mut Bench<'_>, rig: &Rig, length: Duration) -> io::Result<()> {
    let until = Instant::now() + length;
    while Instant::now() < until {
        relay.hear(rig)?;
        bench.advance_us(20_000)?;
        relay.forward(bench, rig)?;
        thread::sleep(Duration::from_millis(20));
    }
    Ok(())
}

fn await_state(
    relay: &mut Relay,
    bench: &mut Bench<'_>,
    rig: &Rig,
    token: &str,
    found: impl Fn(&Value) -> bool,
    what: &str,
) -> io::Result<Value> {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        pump(relay, bench, rig, Duration::from_secs(2))?;
        if let Some(states) = read_json("/api/states", token)?
            && let Some(state) = states
                .as_array()
                .and_then(|all| all.iter().find(|state| found(state)))
        {
            return Ok(state.clone());
        }
        if Instant::now() > deadline {
            return Err(io::Error::other(format!(
                "Home Assistant never showed {what}"
            )));
        }
    }
}

fn play(token: &str) -> io::Result<Vec<String>> {
    let profile = lights()?;
    device_preview::bench!(rig, bench, profile, |rig| rig.broker.set_reachable(false));
    let mut relay = Relay::new();
    let mut seen = Vec::new();
    bench.type_line("wifi join session-net\tsession-passphrase")?;
    bench.type_line(&format!(
        "broker {BROKER_ADDRESS}\t{KNOB_USER}\t{KNOB_PASSWORD}"
    ))?;
    let deadline = Instant::now() + Duration::from_secs(30);
    while !rig.broker.connected() {
        if Instant::now() > deadline {
            return Err(io::Error::other("the knob never connected to the broker"));
        }
        pump(&mut relay, &mut bench, &rig, Duration::from_millis(200))?;
    }
    seen.push("knob connected to the broker before Home Assistant took it".to_owned());
    add_broker(token)?;
    let dial = await_state(
        &mut relay,
        &mut bench,
        &rig,
        token,
        |state| {
            state["entity_id"]
                .as_str()
                .is_some_and(|id| id.starts_with("event."))
                && state["attributes"]["event_types"]
                    .as_array()
                    .is_some_and(|types| {
                        types.iter().filter_map(Value::as_str).eq([
                            "clockwise",
                            "counterclockwise",
                            "tap",
                        ])
                    })
        },
        "the dial",
    )?;
    let entity = dial["entity_id"].as_str().unwrap_or_default().to_owned();
    seen.push(format!(
        "Home Assistant listed {entity} after its start asked for the announcement"
    ));
    let one = |value: Value| Value::Array(Vec::from([value]));
    json_call(
        "/api/config/automation/config/knob_clockwise",
        Some(token),
        &json!({
            "alias": "Count the clockwise detents of the knob",
            "mode": "queued",
            "max": 50,
            "triggers": one(json!({ "trigger": "state", "entity_id": entity })),
            "conditions": one(json!({
                "condition": "template",
                "value_template": "{{ trigger.to_state.attributes.event_type == 'clockwise' }}"
            })),
            "actions": one(json!({
                "action": "counter.increment",
                "target": { "entity_id": "counter.dial_clockwise" }
            })),
        }),
    )?;
    let automation = await_state(
        &mut relay,
        &mut bench,
        &rig,
        token,
        |state| state["attributes"]["id"] == "knob_clockwise" && state["state"] == "on",
        "the automation",
    )?;
    seen.push(format!(
        "Home Assistant loaded {} and turned it on",
        automation["entity_id"]
    ));
    for _ in 0..CLOCKWISE_DETENTS {
        bench.detent(Turn::Clockwise)?;
        pump(&mut relay, &mut bench, &rig, Duration::from_millis(500))?;
    }
    bench.detent(Turn::Counterclockwise)?;
    let last = await_state(
        &mut relay,
        &mut bench,
        &rig,
        token,
        |state| {
            state["entity_id"] == entity.as_str()
                && state["attributes"]["event_type"] == "counterclockwise"
        },
        "the last event",
    )?;
    seen.push(format!(
        "the dial holds the last event type {}",
        last["attributes"]["event_type"]
    ));
    pump(&mut relay, &mut bench, &rig, Duration::from_secs(2))?;
    let counted = await_state(
        &mut relay,
        &mut bench,
        &rig,
        token,
        |state| {
            state["entity_id"] == "counter.dial_clockwise"
                && state["state"]
                    .as_str()
                    .and_then(|count| count.parse::<usize>().ok())
                    == Some(CLOCKWISE_DETENTS)
        },
        "the counted detents",
    )?;
    seen.push(format!(
        "the automation counted {} clockwise detents and skipped the counterclockwise one",
        counted["state"]
    ));
    relay.drop_connection();
    let gone = await_state(
        &mut relay,
        &mut bench,
        &rig,
        token,
        |state| state["entity_id"] == entity.as_str() && state["state"] == "unavailable",
        "an unavailable dial",
    )?;
    seen.push(format!(
        "the retained offline made the dial {} after the connection ended without a word",
        gone["state"]
    ));
    Ok(seen)
}

pub fn session() -> io::Result<()> {
    let root = Path::new(DIRECTORY);
    prepare(root)?;
    let containers = start(root)?;
    let outcome = onboard().and_then(|token| play(&token));
    if outcome.is_err() {
        for name in [ASSISTANT_NAME, BROKER_NAME] {
            let output = Command::new("docker")
                .args(["logs", "--tail", "300", name])
                .output()?;
            fs::write(
                root.join(format!("{name}.log")),
                [output.stdout, output.stderr].concat(),
            )?;
        }
    }
    drop(containers);
    for line in outcome? {
        println!("phase=assistant {line}");
    }
    println!("phase=assistant verdict=passed");
    Ok(())
}
