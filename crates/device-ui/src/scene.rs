use crate::{
    canvas::Canvas,
    icon::Icon,
    screen::{
        AudioSheet, BatteryView, BluetoothList, BusSheet, CardSheet, DeviceList, DiagnosticsList,
        DialView, DisplayList, Entry, GaugesSheet, KeyGrid, LayerView, Level, LinkSheet,
        MicrophonesSheet, ProfilesSheet, ProgramSheet, RingMenu, SettingsList, Shelf, SystemList,
        TimersList, ToolList, ToolView, UsbSheet, ValueList, WifiSheet, WirelessList,
    },
};
use device_core::{
    app::View,
    binding::{Page, Profile},
    diagnostics::{
        AudioCounters, BusAnswers, CardAnswer, LinkCounters, MicrophoneReading, ProgramReading,
        Sheet, UsbCounters, WifiReading,
    },
    host::HostGauges,
    link::Transport,
    mqtt::ClientPhase,
    power::Battery,
    settings::Settings,
    system::{Holdings, Radios, ReportHost, SystemRows, WirelessRows},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Status {
    pub volume: Option<u8>,
    pub battery: Battery,
    pub bus: BusAnswers,
    pub usb: UsbCounters,
    pub card: Option<CardAnswer>,
    pub link: LinkCounters,
    pub shelf: Shelf,
    pub audio: AudioCounters,
    pub microphones: MicrophoneReading,
    pub program: ProgramReading,
    pub wifi: WifiReading,
    pub broker: ClientPhase,
    pub gauges: HostGauges,
    pub radios: Radios,
    pub carrier: Option<Transport>,
}

pub fn draw(
    canvas: &mut Canvas<'_>,
    profile: &Profile,
    view: View,
    settings: Settings,
    status: Status,
) {
    let volume = status.volume;
    let holdings = Holdings::of(status.gauges, status.wifi.station);
    match view {
        View::Layer(layer) => {
            if let Some(shown) = profile.layer(layer) {
                let name = shown.name();
                LayerView {
                    layer: Entry {
                        icon: shown.icon(),
                        label: name.as_str(),
                    },
                    index: layer,
                    count: profile.layer_count(),
                    level: volume.filter(|_| shown.turns_volume()).map(Level::percent),
                }
                .draw(canvas);
            }
        }
        View::Menu { chosen } => {
            let layers = || (0..profile.layer_count()).filter_map(|index| profile.layer(index));
            let mut names = [None; Profile::LAYERS];
            for (name, layer) in names.iter_mut().zip(layers()) {
                *name = Some(layer.name());
            }
            let mut entries = [Entry {
                icon: Icon::Info,
                label: "",
            }; Profile::LAYERS];
            let mut count = 0;
            for ((entry, name), layer) in
                entries.iter_mut().zip(names.iter().flatten()).zip(layers())
            {
                *entry = Entry {
                    icon: layer.icon(),
                    label: name.as_str(),
                };
                count += 1;
            }
            RingMenu {
                entries: entries.get(..count).unwrap_or(&[]),
                chosen: usize::from(chosen),
            }
            .draw(canvas);
        }
        View::System { chosen } => {
            SystemList {
                rows: SystemRows::of(
                    profile,
                    status.radios,
                    ReportHost::carried_by(status.carrier),
                )
                .as_slice(),
                chosen,
            }
            .draw(canvas);
        }
        View::Settings { chosen } => SettingsList { chosen, settings }.draw(canvas),
        View::Device { chosen } => DeviceList {
            chosen,
            battery: status.battery,
        }
        .draw(canvas),
        View::Diagnostics { chosen } => DiagnosticsList { chosen }.draw(canvas),
        View::Sheet(Sheet::Bus) => BusSheet {
            answers: status.bus,
        }
        .draw(canvas),
        View::Sheet(Sheet::Usb) => UsbSheet {
            counters: status.usb,
        }
        .draw(canvas),
        View::Sheet(Sheet::Card) => CardSheet {
            answer: status.card,
        }
        .draw(canvas),
        View::Sheet(Sheet::Link) => LinkSheet {
            counters: status.link,
        }
        .draw(canvas),
        View::Sheet(Sheet::Profiles) => ProfilesSheet {
            shelf: status.shelf,
        }
        .draw(canvas),
        View::Sheet(Sheet::Audio) => AudioSheet {
            counters: status.audio,
        }
        .draw(canvas),
        View::Sheet(Sheet::Microphones) => MicrophonesSheet {
            reading: status.microphones,
        }
        .draw(canvas),
        View::Sheet(Sheet::Program) => ProgramSheet {
            reading: status.program,
        }
        .draw(canvas),
        View::Sheet(Sheet::Wifi) => WifiSheet {
            reading: status.wifi,
            broker: status.broker,
        }
        .draw(canvas),
        View::Sheet(Sheet::Gauges) => GaugesSheet {
            gauges: status.gauges,
        }
        .draw(canvas),
        View::Dial(dial) => DialView { dial }.draw(canvas),
        View::Timers { chosen } => TimersList { chosen }.draw(canvas),
        View::Wireless { chosen } => WirelessList {
            rows: WirelessRows::of(status.radios, holdings).as_slice(),
            chosen,
        }
        .draw(canvas),
        View::Bluetooth { chosen } => BluetoothList { chosen, settings }.draw(canvas),
        View::Display { chosen } => DisplayList { chosen, settings }.draw(canvas),
        View::Values { setting, chosen } => ValueList { setting, chosen }.draw(canvas),
        View::Tools { chosen } => ToolList { chosen, holdings }.draw(canvas),
        View::Tool(readout) => ToolView { readout }.draw(canvas),
        View::Battery => BatteryView {
            battery: status.battery,
        }
        .draw(canvas),
        View::Keys { page, chosen } => {
            if let Some(held) = profile.page(page) {
                let title = held.name();
                let keys = || (0..held.key_count()).filter_map(|index| held.key(index));
                let mut names = [None; Page::KEYS];
                for (name, key) in names.iter_mut().zip(keys()) {
                    *name = Some(key.name());
                }
                let mut entries = [Entry {
                    icon: Icon::Info,
                    label: "",
                }; Page::KEYS];
                let mut count = 0;
                for ((entry, name), key) in
                    entries.iter_mut().zip(names.iter().flatten()).zip(keys())
                {
                    *entry = Entry {
                        icon: key.icon(),
                        label: name.as_str(),
                    };
                    count += 1;
                }
                KeyGrid {
                    title: title.as_str(),
                    keys: entries.get(..count).unwrap_or(&[]),
                    more: profile.has_more_pages(),
                    chosen: usize::from(chosen),
                }
                .draw(canvas);
            }
        }
    }
}
