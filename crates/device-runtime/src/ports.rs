use core::future::Future;
use device_core::{
    broker::Revealed,
    console::Reply,
    diagnostics::{CardAnswer, ProgramCounters, ProgramStart, UsbCounters},
    hid::Report,
    input::{keys::KeySample, knob::KnobSample},
    mqtt::Status,
    settings::{RECORD_BYTES, RadioHost},
    time::Micros,
    update::Revision,
};

/// The clock that stamps every sample and paces every wait.
///
/// The clock never moves backward.
/// The timer of the chip can step back while the motor spins, so the adapter has to guard it, as the hardware reference requires.
/// Each wait ends at an instant, and a clock that stepped back would stretch every wait by its step.
pub trait Timebase {
    /// The time since the device started.
    fn now(&self) -> Micros;

    /// Completes once the clock reaches the instant.
    fn wait_until(&self, at: Micros) -> impl Future<Output = ()>;
}

/// The two knob switches behind the adapter that samples them.
///
/// The adapter stamps each sample when it takes it and queues it, so a late call loses no detent.
/// After a sample that shows a level change, it takes the settle samples of the board before it pauses.
/// The samples then prove the spacing of two steps, so a disturbed clock across a pause loses no detent.
/// Dropping the returned future loses no sample.
pub trait KnobIo {
    /// Completes with the oldest queued sample.
    fn next(&mut self) -> impl Future<Output = KnobSample>;
}

/// The two side keys behind the adapter that samples them.
///
/// The adapter stamps and queues each sample as the knob adapter does.
/// After a sample that shows a level change, it takes the settle samples of the board before it pauses.
/// A disturbed clock then leaves no key level unsettled at a pause.
/// Dropping the returned future loses no sample.
pub trait KeysIo {
    /// Completes with the oldest queued sample.
    fn next(&mut self) -> impl Future<Output = KeySample>;
}

/// The capacitive controller took no level or no bus transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ControllerFault;

/// The capacitive controller behind its reset line and its bus address.
///
/// Each call returns after the level holds or the transfer ends, so the runtime owns every wait between two calls.
pub trait ControllerIo {
    /// Holds the controller in reset or lets it run.
    ///
    /// # Errors
    ///
    /// Returns a fault when the line takes no level.
    fn reset(&mut self, asserted: bool) -> Result<(), ControllerFault>;

    /// Writes the bytes in one bus transfer.
    ///
    /// # Errors
    ///
    /// Returns a fault when the controller takes no transfer.
    fn write(&mut self, bytes: &[u8]) -> Result<(), ControllerFault>;

    /// Reads the bytes in one bus transfer.
    ///
    /// # Errors
    ///
    /// Returns a fault when the controller gives no transfer.
    fn read(&mut self, bytes: &mut [u8]) -> Result<(), ControllerFault>;
}

/// The real-time clock took no bus transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockFault;

/// The real-time clock behind its bus address.
///
/// A write names the first register in its first byte, and a read takes the registers from the one that the last write named.
pub trait ClockIo {
    /// Writes the bytes in one bus transfer.
    ///
    /// # Errors
    ///
    /// Returns a fault when the clock takes no transfer.
    fn write(&mut self, bytes: &[u8]) -> Result<(), ClockFault>;

    /// Reads the bytes in one bus transfer.
    ///
    /// # Errors
    ///
    /// Returns a fault when the clock gives no transfer.
    fn read(&mut self, bytes: &mut [u8]) -> Result<(), ClockFault>;
}

/// The power manager took no bus transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PowerFault;

/// The power manager behind its bus address.
pub trait PowerIo {
    /// Reads one register in one bus transfer, which writes the register and reads its value after a repeated start.
    ///
    /// # Errors
    ///
    /// Returns a fault when the power manager takes no transfer.
    fn read(&mut self, register: u8) -> Result<u8, PowerFault>;
}

/// The motion sensor took no bus transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MotionFault;

/// The motion sensor behind its bus address.
pub trait MotionIo {
    /// Writes a register and its value in one bus transfer.
    ///
    /// # Errors
    ///
    /// Returns a fault when the motion sensor takes no transfer.
    fn write(&mut self, bytes: [u8; 2]) -> Result<(), MotionFault>;

    /// Reads the registers from one register on in one bus transfer, which writes the register and reads after a repeated start.
    ///
    /// # Errors
    ///
    /// Returns a fault when the motion sensor takes no transfer.
    fn read(&mut self, register: u8, bytes: &mut [u8]) -> Result<(), MotionFault>;
}

/// The playback codec took no bus transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlaybackFault;

/// The playback codec behind its bus address, with the switch of the amplifier that follows it.
///
/// The adapter of the shared bus holds the amplifier line, as it holds the reset line of the capacitive controller.
pub trait PlaybackIo {
    /// Writes a register and its value in one bus transfer.
    ///
    /// # Errors
    ///
    /// Returns a fault when the codec takes no transfer.
    fn write(&mut self, register: u8, value: u8) -> Result<(), PlaybackFault>;

    /// Reads one register in one bus transfer, which writes the register and reads its value after a repeated start.
    ///
    /// # Errors
    ///
    /// Returns a fault when the codec takes no transfer.
    fn read(&mut self, register: u8) -> Result<u8, PlaybackFault>;

    /// Turns the amplifier on or off, and the amplifier starts off.
    fn amplify(&mut self, on: bool);
}

/// The input codec took no bus transfer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CaptureFault;

/// The input codec behind its bus address.
pub trait CaptureIo {
    /// Writes a register and its value in one bus transfer.
    ///
    /// # Errors
    ///
    /// Returns a fault when the codec takes no transfer.
    fn write(&mut self, register: u8, value: u8) -> Result<(), CaptureFault>;

    /// Reads one register in one bus transfer, which writes the register and reads its value after a repeated start.
    ///
    /// # Errors
    ///
    /// Returns a fault when the codec takes no transfer.
    fn read(&mut self, register: u8) -> Result<u8, CaptureFault>;
}

/// The stream of samples to the speaker and of frames from both microphones.
///
/// The clocks of the stream run from the construction of the board, because both codecs need them for each of their steps.
/// A stream without samples plays silence.
pub trait AudioIo {
    /// Takes the samples that fit without a wait, plays each one on both channels, and returns how many it took.
    ///
    /// The stream plays the samples in the order of their taking.
    /// A sample that waits behind no other one sounds within the lag that the board crate states.
    fn play(&mut self, samples: &[i16]) -> usize;

    /// Gives the frames of both microphones that arrived without a wait, the left one first, and returns how many it gave.
    ///
    /// The stream keeps the frames that the ring of the board crate holds, and it drops older ones.
    fn listen(&mut self, frames: &mut [[i16; 2]]) -> usize;
}

/// The panel took no level, no command, or no frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PanelFault;

/// The panel behind its reset line, its command channel, and its pixel stream.
///
/// Each call returns after the level holds or the command ends, so the runtime owns every wait between two calls.
pub trait PanelIo {
    /// Holds the panel in reset or lets it run.
    ///
    /// # Errors
    ///
    /// Returns a fault when the line takes no level.
    fn reset(&mut self, asserted: bool) -> Result<(), PanelFault>;

    /// Sends one command with its parameter bytes.
    ///
    /// # Errors
    ///
    /// Returns a fault when the panel takes no command.
    fn write(&mut self, opcode: u8, parameters: &[u8]) -> Result<(), PanelFault>;

    /// Reads bytes with one command.
    ///
    /// # Errors
    ///
    /// Returns a fault when the panel gives no answer.
    fn read(&mut self, opcode: u8, bytes: &mut [u8]) -> Result<(), PanelFault>;

    /// Starts the pixel stream of the display link.
    ///
    /// # Errors
    ///
    /// Returns a fault when the link starts no stream.
    fn stream(&mut self) -> Result<(), PanelFault>;

    /// The frame that the next [`PanelIo::present`] shows.
    ///
    /// The frame holds two bytes per pixel in row order, with the low byte of each 16-bit pixel first.
    fn frame(&mut self) -> &mut [u8];

    /// Shows the frame and completes once the panel has taken it.
    ///
    /// # Errors
    ///
    /// Returns a fault when the panel takes no frame.
    fn present(&mut self) -> impl Future<Output = Result<(), PanelFault>>;
}

/// What the motor driver does with the motor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Drive {
    /// Lets the motor run out.
    Coast,
    Spin,
    Brake,
}

/// The vibration motor behind its driver.
///
/// The adapter guards the system timer while the motor spins, as the hardware reference requires.
pub trait MotorIo {
    /// Sets what the driver does until the next call.
    fn drive(&mut self, drive: Drive);
}

/// The store gave or took no settings record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StoreFault;

/// The store that keeps the settings record across restarts.
pub trait SettingsStore {
    /// Reads the stored record.
    ///
    /// # Errors
    ///
    /// Returns a fault when the store holds no record or gives none.
    fn load(&mut self, record: &mut [u8; RECORD_BYTES]) -> Result<(), StoreFault>;

    /// Writes the record, which every later [`SettingsStore::load`] has to give back.
    ///
    /// # Errors
    ///
    /// Returns a fault when the store takes no record.
    fn save(&mut self, record: &[u8; RECORD_BYTES]) -> Result<(), StoreFault>;
}

/// The store that keeps one profile record in each slot across restarts.
pub trait ProfileStore {
    /// Reads the record of a slot into the buffer and returns its length.
    ///
    /// # Errors
    ///
    /// Returns a fault when the slot holds no record, the record outgrows the buffer, or the store gives none.
    fn load(&mut self, slot: u8, record: &mut [u8]) -> Result<usize, StoreFault>;

    /// Writes the record of a slot, which every later load of that slot has to give back.
    ///
    /// # Errors
    ///
    /// Returns a fault when the store takes no record.
    fn save(&mut self, slot: u8, record: &[u8]) -> Result<(), StoreFault>;
}

/// The text console on the serial side of the plug, which a person types into.
pub trait ConsoleIo {
    /// Waits for bytes that a person typed and copies some of them into the buffer.
    ///
    /// Dropping the returned future loses no byte.
    fn read(&mut self, buffer: &mut [u8]) -> impl Future<Output = usize>;

    /// Writes one reply of the console and its line end.
    ///
    /// No reply holds a byte of a passphrase, so an adapter writes it as it stands.
    fn reply(&mut self, reply: &Reply);
}

/// The store that keeps the credentials record of one Wi-Fi network across restarts.
///
/// The serial task keeps and forgets a record, and the network task loads it, so both tasks share the store by reference.
/// The console task keeps and forgets a record as the serial task does.
/// The serial task hands it a record only after the credentials decoder of the core accepted that record.
/// The bytes hold the passphrase as given, so an adapter logs their length at most.
pub trait CredentialsStore {
    /// Reads the kept record into the buffer and returns its length.
    ///
    /// # Errors
    ///
    /// Returns a fault when the store holds no record, the record outgrows the buffer, or the store gives none.
    fn load(&self, record: &mut [u8]) -> Result<usize, StoreFault>;

    /// Writes the record in place of the one before.
    ///
    /// # Errors
    ///
    /// Returns a fault when the store takes no record.
    fn keep(&self, record: &[u8]) -> Result<(), StoreFault>;

    /// Drops the kept record, so the store holds no credentials.
    ///
    /// # Errors
    ///
    /// Returns a fault when the store can't drop the record.
    fn forget(&self) -> Result<(), StoreFault>;
}

impl<T: CredentialsStore> CredentialsStore for &T {
    fn load(&self, record: &mut [u8]) -> Result<usize, StoreFault> {
        (**self).load(record)
    }

    fn keep(&self, record: &[u8]) -> Result<(), StoreFault> {
        (**self).keep(record)
    }

    fn forget(&self) -> Result<(), StoreFault> {
        (**self).forget()
    }
}

/// The store that keeps the record of the broker for Home Assistant across restarts.
///
/// The serial task and the console task keep and forget a record, so both tasks share the store by reference.
/// Each task hands it a record only after the broker decoder of the core accepted that record.
/// The bytes hold the host and the password as given, so an adapter logs their length at most.
pub trait BrokerStore {
    /// Reads the kept record into the buffer and returns its length.
    ///
    /// # Errors
    ///
    /// Returns a fault when the store holds no record, the record outgrows the buffer, or the store gives none.
    fn load(&self, record: &mut [u8]) -> Result<usize, StoreFault>;

    /// Writes the record in place of the one before.
    ///
    /// # Errors
    ///
    /// Returns a fault when the store takes no record.
    fn keep(&self, record: &[u8]) -> Result<(), StoreFault>;

    /// Drops the kept record, so the store holds no broker.
    ///
    /// # Errors
    ///
    /// Returns a fault when the store can't drop the record.
    fn forget(&self) -> Result<(), StoreFault>;
}

impl<T: BrokerStore> BrokerStore for &T {
    fn load(&self, record: &mut [u8]) -> Result<usize, StoreFault> {
        (**self).load(record)
    }

    fn keep(&self, record: &[u8]) -> Result<(), StoreFault> {
        (**self).keep(record)
    }

    fn forget(&self) -> Result<(), StoreFault> {
        (**self).forget()
    }
}

/// What the client of the broker reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrokerChange {
    /// The client connected to the broker and subscribed to the status topic of Home Assistant.
    Connected,
    /// The connection ended, and the client connects again on its own.
    Disconnected,
    /// Home Assistant published this status on its status topic.
    Assistant(Status),
}

/// How the client hands one message to the broker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// Quality of service 0, under which the broker takes the message at most once.
    AtMostOnce,
    /// Quality of service 1, under which the client sends the message again until the broker confirms it.
    AtLeastOnce,
}

/// One message for the broker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Publish<'a> {
    pub topic: &'a str,
    pub payload: &'a [u8],
    pub delivery: Delivery,
    /// The broker keeps the message for each later subscriber of the topic.
    pub retain: bool,
}

/// What a client needs to connect, without a debug form, because the broker fields can hold a password.
pub struct Connection<'a> {
    /// The host, the port, the user, and the password of the kept broker.
    pub broker: Revealed<'a>,
    /// The identifier of the client, which names the knob to the broker.
    pub client: &'a str,
    /// The topic on which the broker publishes a retained `offline` when the connection ends without a word.
    pub will: &'a str,
    /// The topic to which the client subscribes at each connection.
    pub status: &'a str,
}

/// The client took no message, because it holds no connection or no room for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrokerFault;

/// The client of the broker for Home Assistant.
///
/// The client of the framework connects again on its own after a lost connection, so the port carries no wait between attempts.
pub trait BrokerIo {
    /// The address of the chip, from which the node of the topics comes.
    fn chip(&self) -> [u8; 6];

    /// Starts a client in place of any client before, and the broker publishes a retained `offline` on the topic in `will` when that client leaves without a word.
    ///
    /// The client subscribes to the status topic at each connection before it reports [`BrokerChange::Connected`].
    /// It connects again on its own after each lost connection until [`BrokerIo::stop`].
    /// The adapter copies what it keeps, and it logs the lengths of the host, the user, and the password at most.
    fn start(&mut self, connection: &Connection<'_>);

    /// Ends the client after the messages that it took before, and [`BrokerIo::changed`] reports nothing from the return on until the next start.
    fn stop(&mut self);

    /// Hands one message to the connected client without a wait.
    ///
    /// # Errors
    ///
    /// Returns a fault when the client holds no connection or takes no more messages.
    fn publish(&mut self, message: &Publish<'_>) -> Result<(), BrokerFault>;

    /// Completes with the next change of the client.
    ///
    /// Dropping the returned future loses no change.
    fn changed(&mut self) -> impl Future<Output = BrokerChange>;
}

/// What the radio reports about the link to the network of its last join.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WifiChange {
    /// The radio joined the network.
    Joined,
    /// The radio failed to join the network.
    Failed,
    /// The joined link dropped.
    Lost,
}

/// The Wi-Fi radio of the coprocessor, which joins one network at a time.
///
/// A join and a leave return at once, so the tasks never wait for the radio.
pub trait WifiIo {
    /// Whether the board holds the Wi-Fi part of the radio, so the wireless list offers the row `Wi-Fi`.
    fn present(&self) -> bool;

    /// Starts to join the network with the name and the passphrase, or without a passphrase for an open network.
    ///
    /// The radio leaves the network that it joined before.
    /// [`WifiIo::changed`] reports the outcome, and from the return on it reports the link of this join alone, so a change that an earlier join left never counts.
    /// An adapter logs the lengths of the name and the passphrase at most.
    fn join(&mut self, ssid: &[u8], passphrase: Option<&[u8]>);

    /// Leaves the network, and [`WifiIo::changed`] reports nothing from the return on until the next join.
    fn leave(&mut self);

    /// Completes with the next change of the link.
    ///
    /// Dropping the returned future loses no change.
    fn changed(&mut self) -> impl Future<Output = WifiChange>;
}

/// The network gave no time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeFault;

/// The client of the time protocol, which asks a joined network for the time.
pub trait NetworkTime {
    /// Asks the network for the time and completes with the seconds since the Unix epoch in universal time.
    ///
    /// Dropping the returned future abandons the ask.
    ///
    /// # Errors
    ///
    /// Returns a fault when the network gives no time within the wait of the adapter.
    fn synchronize(&mut self) -> impl Future<Output = Result<u64, TimeFault>>;
}

/// The update slot opened no update, took no bytes, or refused the finished image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateFault;

/// The update slot of the flash, which takes a new app image while the running image stays.
///
/// The serial task writes the bytes of an image in order, after the update check of the core accepted its first bytes.
/// The running image starts next until a finished update names the new one.
pub trait UpdateIo {
    /// The revision of the chip, which the update check compares with the revisions that an image accepts.
    fn revision(&self) -> Revision;

    /// Opens an update of an image of `length` bytes.
    ///
    /// # Errors
    ///
    /// Returns a fault when the slot opens no update.
    fn begin(&mut self, length: u32) -> Result<(), UpdateFault>;

    /// Writes the bytes after the bytes that the update took before.
    ///
    /// # Errors
    ///
    /// Returns a fault when the slot takes no bytes, after which the serial task abandons the update.
    fn write(&mut self, bytes: &[u8]) -> Result<(), UpdateFault>;

    /// Ends the update, checks the image, and makes the next start of the chip run it.
    ///
    /// # Errors
    ///
    /// Returns a fault when the slot refuses the image, after which the serial task abandons the update.
    fn finish(&mut self) -> Result<(), UpdateFault>;

    /// Drops the open update, so the running image stays the one that starts next.
    fn abandon(&mut self);

    /// Starts the image of the finished update, which a firmware adapter does with a restart of the chip.
    fn boot(&mut self);
}

/// The link dropped before the host took a report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LinkLost;

/// A byte channel to a program on the host, such as the serial interface of the USB port.
///
/// The channel starts without a program.
pub trait ByteLink {
    /// Waits for bytes from the program and copies some of them into the buffer.
    ///
    /// Dropping the returned future loses no byte.
    ///
    /// # Errors
    ///
    /// Returns [`LinkLost`] once after the program left, and the channel drops the bytes of a frame that the program began.
    fn read(&mut self, buffer: &mut [u8]) -> impl Future<Output = Result<usize, LinkLost>>;

    /// Sends the bytes to the program that holds the channel.
    ///
    /// # Errors
    ///
    /// Returns [`LinkLost`] when no program holds the channel, and no byte of the call reaches a later program.
    fn write(&mut self, bytes: &[u8]) -> impl Future<Output = Result<(), LinkLost>>;
}

/// One link that carries reports to a host.
///
/// The link starts without a host.
pub trait HidIo {
    /// Completes when the link changes, with whether a host can take reports.
    ///
    /// Dropping the returned future loses no change.
    fn changed(&mut self) -> impl Future<Output = bool>;

    /// Sends one report and completes once the host took it.
    ///
    /// A link that can't deliver a report counts as lost, and [`HidIo::changed`] reports the loss next.
    ///
    /// # Errors
    ///
    /// Returns [`LinkLost`] when the link drops first, and such a report never completes later.
    fn send(&mut self, report: Report) -> impl Future<Output = Result<(), LinkLost>>;
}

/// The radio of the coprocessor, which keeps three hosts and carries the reports to one of them.
pub trait BluetoothIo {
    /// Whether the board holds the Bluetooth part of the radio, so the wireless list offers the row `Bluetooth`.
    fn present(&self) -> bool;

    /// Moves the radio to a host.
    ///
    /// The link of the earlier host drops.
    /// From the return on, [`HidIo::changed`] reports the link of the chosen host alone, so a change that the earlier host left in the queue never counts for the next one.
    fn choose(&mut self, host: RadioHost);

    /// Forgets the bond of the chosen host and accepts a new host in its place.
    ///
    /// The link of the chosen host drops, and [`HidIo::changed`] reports the link of the new host from the return on.
    fn pair(&mut self);
}

/// The counters of the USB port, which the USB sheet shows.
pub trait UsbWatch {
    /// Reads the counters of the port without waiting.
    fn counters(&mut self) -> UsbCounters;
}

/// The start of the parts that come up before the tasks and the counters that the firmware keeps outside them, which the program sheet shows.
pub trait ProgramIo {
    /// The start of each part, which stays the same while the program runs.
    fn start(&self) -> ProgramStart;

    /// Reads the counters without waiting.
    fn counters(&mut self) -> ProgramCounters;
}

/// The card slot, which the card sheet shows.
pub trait CardIo {
    /// Starts a check without waiting and supersedes an earlier request.
    fn request(&mut self);
    /// Takes the answer to the latest request without waiting.
    fn answer(&mut self) -> Option<CardAnswer>;
}

/// The instrument interface refused the packets of one transition, which drop whole.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiRefused;

/// The USB interface that carries Musical Instrument Digital Interface (MIDI) event packets to a host.
pub trait MidiIo {
    /// Queues the event packets of one transition, every packet or none, without waiting.
    ///
    /// # Errors
    ///
    /// Returns [`MidiRefused`] when no host holds the interface or its queue lacks room for every packet, and queues nothing then.
    fn send(&mut self, packets: &[[u8; 4]]) -> Result<(), MidiRefused>;
}
