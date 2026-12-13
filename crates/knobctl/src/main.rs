use device_core::profile::{RECORD_CAPACITY, decode, encode};
use host_link::message::{Level, Message, Offset};
use knobctl::{
    apply::{ApplyFault, apply},
    broker::{self, BrokerFault},
    client::{Answer, Client, ClientFault, Transport, Welcome},
    clock::sent_line,
    daemon::{
        ConfigFault, Daemon, Deed, Load, Look, config, free_memory, front_app, front_asn,
        load_average, memory_pressure, processor_load, processors, utc_offset, volume_settings,
    },
    dial::{self, DialWordsFault},
    text::{TextFault, from_text, to_text},
    transport::{Serial, Socket},
    update::{self, UpdateFault},
    wifi::{Request, WifiFault, request},
};
use std::{
    env, fmt, fs,
    io::{self, Write},
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const HELP: &str = "\
Usage: knobctl (--port PATH | --simulator PATH) COMMAND

Commands:
  status             print the active slot, the filled slots, and the firmware
  select SLOT        select the profile in a slot
  export SLOT [FILE] write the profile of a slot as text to a file or the output
  apply FILE SLOT    write the profile of a text file into a slot and read it back
  daemon CONFIG      follow the frontmost app, show the volume and the load, and run host actions
  dial --label TEXT [--value N] [--min N] [--max N]
                     show a dial and print a line for each turn and tap until the device closes it
  wifi SSID          keep the credentials of a network, with its passphrase on the first line of the input
  wifi --open SSID   keep the credentials of an open network
  wifi --forget      forget the kept credentials
  broker HOST[:PORT] keep a broker for Home Assistant that takes no user
  broker HOST[:PORT] --user USER
                     keep a broker with a user, with its password on the first line of the input
  broker HOST[:PORT] --user USER --no-password
                     keep a broker with a user that takes no password
  broker --forget    forget the kept broker
  update FILE        write the app image of a file to the device, which then starts it
  time               send the clock and the local offset of the Mac to the device once

The device starts again after an apply, and knobctl waits for it to return.
A dial runs from 0 to 100 by default and starts at its lowest bound.";

const RETURN_WAIT: Duration = Duration::from_secs(20);

#[derive(Debug)]
enum Fault {
    Usage(String),
    Channel(PathBuf, io::Error),
    Client(ClientFault),
    Text(PathBuf, TextFault),
    Config(PathBuf, ConfigFault),
    File(PathBuf, io::Error),
    Record,
    Apply(ApplyFault),
    Wifi(WifiFault),
    Broker(BrokerFault),
    Update(UpdateFault),
    Dial(DialWordsFault),
    Clock,
}

impl fmt::Display for Fault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Usage(problem) => write!(formatter, "{problem}\n\n{HELP}"),
            Self::Dial(fault) => fault.fmt(formatter),
            Self::Channel(path, error) => write!(formatter, "{}: {error}", path.display()),
            Self::Client(fault) => fault.fmt(formatter),
            Self::Text(path, fault) => write!(formatter, "{}: {fault}", path.display()),
            Self::Config(path, fault) => write!(formatter, "{}: {fault}", path.display()),
            Self::File(path, error) => write!(formatter, "{}: {error}", path.display()),
            Self::Record => formatter.write_str("the device gave a record that no profile decodes"),
            Self::Apply(fault) => fault.fmt(formatter),
            Self::Wifi(fault) => fault.fmt(formatter),
            Self::Broker(fault) => fault.fmt(formatter),
            Self::Update(fault) => fault.fmt(formatter),
            Self::Clock => formatter.write_str("the Mac gave no readable clock or local offset"),
        }
    }
}

impl From<ClientFault> for Fault {
    fn from(fault: ClientFault) -> Self {
        Self::Client(fault)
    }
}

#[derive(Debug, Clone)]
enum Channel {
    Port(PathBuf),
    Simulator(PathBuf),
}

enum Opened {
    Port(Serial),
    Simulator(Socket),
}

impl Channel {
    fn open(&self) -> Result<Opened, Fault> {
        match self {
            Self::Port(path) => Serial::open(path)
                .map(Opened::Port)
                .map_err(|error| Fault::Channel(path.clone(), error)),
            Self::Simulator(path) => Socket::connect(path)
                .map(Opened::Simulator)
                .map_err(|error| Fault::Channel(path.clone(), error)),
        }
    }
}

impl Transport for Opened {
    fn send(&mut self, bytes: &[u8]) -> io::Result<()> {
        match self {
            Self::Port(serial) => serial.send(bytes),
            Self::Simulator(socket) => socket.send(bytes),
        }
    }

    fn receive(&mut self, buffer: &mut [u8], wait: Duration) -> io::Result<usize> {
        match self {
            Self::Port(serial) => serial.receive(buffer, wait),
            Self::Simulator(socket) => socket.receive(buffer, wait),
        }
    }
}

fn slot(text: Option<&str>) -> Result<u8, Fault> {
    text.and_then(|text| text.parse().ok())
        .ok_or_else(|| Fault::Usage("name a slot from 0 to 3".to_owned()))
}

fn print_welcome(welcome: &Welcome) {
    let filled: Vec<String> = welcome
        .filled
        .iter()
        .enumerate()
        .filter(|(_, full)| **full)
        .map(|(index, _)| index.to_string())
        .collect();
    println!(
        "firmware {}, active slot {}, filled slots {}",
        welcome.firmware,
        welcome.active,
        filled.join(" ")
    );
}

const LOOK_PERIOD: Duration = Duration::from_millis(500);

fn printed(program: &str, arguments: &[&str]) -> Option<String> {
    let output = Command::new(program).args(arguments).output().ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn load() -> Option<Load> {
    let average = printed("sysctl", &["-n", "vm.loadavg"]).and_then(|text| load_average(&text))?;
    let count = printed("sysctl", &["-n", "hw.logicalcpu"]).and_then(|text| processors(&text))?;
    let free = printed("sysctl", &["-n", "kern.memorystatus_level"])
        .and_then(|text| free_memory(&text))?;
    Some(Load {
        processor: processor_load(average, count),
        memory: memory_pressure(free),
    })
}

fn mac_time() -> Option<(u64, Offset)> {
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|since| since.as_secs());
    let offset = printed("date", &["+%z"]).and_then(|printed| utc_offset(&printed));
    seconds.zip(offset)
}

fn look(at: Duration, wants_load: bool) -> Look {
    let app = printed("lsappinfo", &["front"]).and_then(|front| {
        let asn = front_asn(&front)?.to_owned();
        printed("lsappinfo", &["info", "-only", "bundleid", &asn]).and_then(|info| front_app(&info))
    });
    let volume = printed("osascript", &["-e", "get volume settings"])
        .and_then(|settings| volume_settings(&settings));
    Look {
        app,
        volume,
        time: mac_time(),
        load: wants_load.then(load).flatten(),
        at,
    }
}

const fn lost(fault: &ClientFault) -> bool {
    matches!(fault, ClientFault::Channel(_) | ClientFault::Silent)
}

fn run_action(deed: Option<Deed>, children: &mut Vec<Child>) {
    if let Some(Deed::Run(words)) = deed
        && let Some((program, arguments)) = words.split_first()
    {
        match Command::new(program).args(arguments).spawn() {
            Ok(child) => children.push(child),
            Err(error) => eprintln!("host action {program}: {error}"),
        }
    }
}

fn daemon(channel: &Channel, path: &Path) -> Result<(), Fault> {
    let text = fs::read_to_string(path).map_err(|error| Fault::File(path.to_owned(), error))?;
    let mut daemon =
        Daemon::new(config(&text).map_err(|fault| Fault::Config(path.to_owned(), fault))?);
    let mut children = Vec::new();
    let started = Instant::now();
    loop {
        let (mut client, welcome) = loop {
            match returned(channel) {
                Ok(connected) => break connected,
                Err(fault) => eprintln!("waiting for the device: {fault}"),
            }
        };
        daemon.forget();
        daemon.connected(&welcome);
        let mut gone = false;
        while !gone {
            let at = started.elapsed();
            for deed in daemon.look(&look(at, daemon.wants_load(at))) {
                let sent = match deed {
                    Deed::Select(slot) => client.select(slot).inspect_err(|fault| {
                        if matches!(fault, ClientFault::Refused(_)) {
                            daemon.refused(slot);
                        }
                    }),
                    Deed::Volume { percent, muted } => client.send(&Message::Volume {
                        level: Level::new(percent).unwrap_or(Level::FULL),
                        muted,
                    }),
                    Deed::Time { seconds, offset } => {
                        client.send(&Message::Time { seconds, offset })
                    }
                    Deed::Gauges(load) => {
                        client.send_gauges(&[("Load", load.processor), ("Memory", load.memory)])
                    }
                    Deed::Run(_) => Ok(()),
                };
                if let Err(fault) = sent {
                    gone |= lost(&fault);
                    eprintln!("{fault}");
                }
            }
            match client.next_answer(LOOK_PERIOD) {
                Ok(Some(Answer::Action { id })) => run_action(daemon.action(id), &mut children),
                Ok(_) => {}
                Err(fault) => gone |= lost(&fault),
            }
            while let Some(id) = client.take_action() {
                run_action(daemon.action(id), &mut children);
            }
            children.retain_mut(|child| child.try_wait().ok().flatten().is_none());
        }
    }
}

fn wifi(channel: &Channel, words: &[&str]) -> Result<(), Fault> {
    let request = request(words, io::stdin().lock()).map_err(|fault| match fault {
        WifiFault::Usage => Fault::Usage(fault.to_string()),
        WifiFault::Ssid(_)
        | WifiFault::NoPassphrase
        | WifiFault::Input(_)
        | WifiFault::Passphrase { .. } => Fault::Wifi(fault),
    })?;
    let mut client = Client::new(channel.open()?);
    match request {
        Request::Keep(credentials) => {
            client.keep_credentials(&credentials)?;
            println!("the device keeps the credentials");
        }
        Request::Forget => {
            client.forget_credentials()?;
            println!("the device keeps no credentials");
        }
    }
    Ok(())
}

fn keep_broker(channel: &Channel, words: &[&str]) -> Result<(), Fault> {
    let request = broker::request(words, io::stdin().lock()).map_err(|fault| match fault {
        BrokerFault::Usage => Fault::Usage(fault.to_string()),
        BrokerFault::Address(_)
        | BrokerFault::User(_)
        | BrokerFault::NoPassword
        | BrokerFault::Input(_)
        | BrokerFault::Password { .. } => Fault::Broker(fault),
    })?;
    let mut client = Client::new(channel.open()?);
    match request {
        broker::Request::Keep(kept) => {
            client.keep_broker(&kept)?;
            println!("the device keeps the broker");
        }
        broker::Request::Forget => {
            client.forget_broker()?;
            println!("the device keeps no broker");
        }
    }
    Ok(())
}

fn dial(channel: &Channel, words: &[&str]) -> Result<(), Fault> {
    let shown = dial::request(words).map_err(|fault| match fault {
        DialWordsFault::Usage(problem) => Fault::Usage(problem),
        DialWordsFault::Dial(_) => Fault::Dial(fault),
    })?;
    let mut client = Client::new(channel.open()?);
    client.show_dial(&shown)?;
    let mut output = io::stdout().lock();
    loop {
        let Some(answer) = client.next_dial_event(LOOK_PERIOD)? else {
            continue;
        };
        let Some(line) = dial::line(&answer) else {
            eprintln!("the device closed the dial");
            return Ok(());
        };
        if writeln!(output, "{line}")
            .and_then(|()| output.flush())
            .is_err()
        {
            let _gone = client.close_dial();
            return Ok(());
        }
    }
}

fn returned(channel: &Channel) -> Result<(Client<Opened>, Welcome), Fault> {
    let deadline = Instant::now() + RETURN_WAIT;
    loop {
        thread::sleep(Duration::from_millis(500));
        if let Ok(transport) = channel.open() {
            let mut client = Client::new(transport);
            if let Ok(welcome) = client.hello() {
                return Ok((client, welcome));
            }
        }
        if Instant::now() >= deadline {
            return Err(Fault::Client(ClientFault::Silent));
        }
    }
}

fn run(arguments: &[String]) -> Result<(), Fault> {
    let (channel, rest) = match arguments {
        [option, path, rest @ ..] if option == "--port" => {
            (Channel::Port(PathBuf::from(path)), rest)
        }
        [option, path, rest @ ..] if option == "--simulator" => {
            (Channel::Simulator(PathBuf::from(path)), rest)
        }
        [help] if help == "--help" || help == "-h" => {
            println!("{HELP}");
            return Ok(());
        }
        _ => {
            return Err(Fault::Usage(
                "name the channel with --port or --simulator".to_owned(),
            ));
        }
    };
    let command: Vec<&str> = rest.iter().map(String::as_str).collect();
    if let ["wifi", words @ ..] = command.as_slice() {
        return wifi(&channel, words);
    }
    if let ["broker", words @ ..] = command.as_slice() {
        return keep_broker(&channel, words);
    }
    if let ["dial", words @ ..] = command.as_slice() {
        return dial(&channel, words);
    }
    let mut client = Client::new(channel.open()?);
    match command.as_slice() {
        ["status"] => print_welcome(&client.hello()?),
        ["select", index] => {
            client.select(slot(Some(index))?)?;
            print_welcome(&client.hello()?);
        }
        ["export", index, file @ ..] => {
            let record = client.read(slot(Some(index))?)?;
            let profile = decode(&record).map_err(|_| Fault::Record)?;
            let text = to_text(&profile).map_err(|fault| Fault::Text(PathBuf::new(), fault))?;
            match file {
                [] => print!("{text}"),
                [file] => {
                    fs::write(file, text)
                        .map_err(|error| Fault::File(PathBuf::from(file), error))?;
                }
                _ => return Err(Fault::Usage("export takes one file at most".to_owned())),
            }
        }
        ["apply", file, index] => {
            let path = Path::new(file);
            let text =
                fs::read_to_string(path).map_err(|error| Fault::File(path.to_owned(), error))?;
            let profile = from_text(&text).map_err(|fault| Fault::Text(path.to_owned(), fault))?;
            let mut record = vec![0; RECORD_CAPACITY];
            let length = encode(&profile, &mut record).map_err(|_| Fault::Record)?;
            record.truncate(length);
            let index = slot(Some(index))?;
            println!("writing slot {index}, after which the device starts again");
            let welcome = apply(client, index, &record, || {
                returned(&channel).ok().map(|(client, _)| client)
            })
            .map_err(Fault::Apply)?;
            println!("slot {index} holds the profile");
            print_welcome(&welcome);
        }
        ["update", file] => {
            let path = Path::new(file);
            let image = fs::read(path).map_err(|error| Fault::File(path.to_owned(), error))?;
            println!(
                "writing an image of {} bytes, after which the device starts it",
                image.len()
            );
            update::send(&mut client, &image).map_err(Fault::Update)?;
            println!("the device took the image and starts it");
        }
        ["time"] => {
            let (seconds, offset) = mac_time().ok_or(Fault::Clock)?;
            client.send(&Message::Time { seconds, offset })?;
            client.hello()?;
            println!("{}", sent_line(seconds, offset));
        }
        ["daemon", file] => return daemon(&channel, Path::new(file)),
        _ => return Err(Fault::Usage("name one command".to_owned())),
    }
    Ok(())
}

fn words() -> Result<Vec<String>, Fault> {
    env::args_os()
        .skip(1)
        .map(|word| {
            word.into_string().map_err(|_| {
                Fault::Usage(
                    "an argument isn't UTF-8, and knobctl takes its words as UTF-8 text".to_owned(),
                )
            })
        })
        .collect()
}

fn main() -> ExitCode {
    match words().and_then(|arguments| run(&arguments)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(fault) => {
            eprintln!("error: {fault}");
            ExitCode::FAILURE
        }
    }
}
