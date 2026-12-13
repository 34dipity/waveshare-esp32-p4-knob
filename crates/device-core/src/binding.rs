use crate::{
    hid::{ConsumerUsage, KeyCode, KeyboardReport, Modifiers, PointerReport, Report},
    icon::Icon,
    midi::{Channel, MidiAction},
    mqtt::EventType,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trigger {
    Clockwise,
    Counterclockwise,
    HeldClockwise,
    HeldCounterclockwise,
    Tap,
    DoubleTap,
    SwipeUp,
    SwipeDown,
    SwipeLeft,
    SwipeRight,
}

impl Trigger {
    pub const COUNT: usize = 10;
    pub const ALL: [Self; Self::COUNT] = [
        Self::Clockwise,
        Self::Counterclockwise,
        Self::HeldClockwise,
        Self::HeldCounterclockwise,
        Self::Tap,
        Self::DoubleTap,
        Self::SwipeUp,
        Self::SwipeDown,
        Self::SwipeLeft,
        Self::SwipeRight,
    ];

    #[must_use]
    pub const fn index(self) -> usize {
        self as usize
    }

    #[must_use]
    pub const fn is_held(self) -> bool {
        matches!(self, Self::HeldClockwise | Self::HeldCounterclockwise)
    }

    #[must_use]
    pub const fn is_step(self) -> bool {
        matches!(
            self,
            Self::Clockwise
                | Self::Counterclockwise
                | Self::HeldClockwise
                | Self::HeldCounterclockwise
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hold {
    modifiers: Modifiers,
    opens: KeyCode,
    moves: KeyCode,
}

impl Hold {
    #[must_use]
    pub const fn new(modifiers: Modifiers, opens: KeyCode, moves: KeyCode) -> Option<Self> {
        if modifiers.bits() == Modifiers::NONE.bits() {
            return None;
        }
        Some(Self {
            modifiers,
            opens,
            moves,
        })
    }

    #[must_use]
    pub const fn modifiers(self) -> Modifiers {
        self.modifiers
    }

    #[must_use]
    pub const fn opens(self) -> KeyCode {
        self.opens
    }

    #[must_use]
    pub const fn moves(self) -> KeyCode {
        self.moves
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerChange {
    Next,
    Previous,
    To(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileChange {
    Next,
    Previous,
    To(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    None,
    Consumer(ConsumerUsage),
    Keys(KeyboardReport),
    Pointer(PointerReport),
    Macro(u8),
    Layer(LayerChange),
    Profile(ProfileChange),
    Hold(Hold),
    Host(u16),
    Midi(MidiAction),
    Assistant(EventType),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Name {
    bytes: [u8; Name::CAPACITY],
    length: u8,
}

impl Name {
    pub const CAPACITY: usize = 12;
    const FIRST_PRINTABLE: u8 = 0x20;
    const LAST_PRINTABLE: u8 = 0x7E;

    #[must_use]
    pub const fn new(text: &str) -> Option<Self> {
        let text = text.as_bytes();
        if text.is_empty() || text.len() > Self::CAPACITY {
            return None;
        }
        let mut bytes = [0; Self::CAPACITY];
        let mut index = 0;
        while index < text.len() {
            if text[index] < Self::FIRST_PRINTABLE || text[index] > Self::LAST_PRINTABLE {
                return None;
            }
            bytes[index] = text[index];
            index += 1;
        }
        Some(Self {
            bytes,
            length: index as u8,
        })
    }

    #[must_use]
    pub const fn as_str(&self) -> &str {
        match self.bytes.split_at_checked(self.length as usize) {
            Some((text, _)) => match core::str::from_utf8(text) {
                Ok(text) => text,
                Err(_) => "",
            },
            None => "",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct KnobFeel {
    inverted: bool,
    strokes_per_step: u8,
    haptic: bool,
    accelerates: bool,
}

impl KnobFeel {
    pub const MOST_STROKES_PER_STEP: u8 = 8;
    pub const PLAIN: Self = Self {
        inverted: false,
        strokes_per_step: 1,
        haptic: true,
        accelerates: false,
    };

    #[must_use]
    pub const fn new(inverted: bool, strokes_per_step: u8, haptic: bool) -> Option<Self> {
        if strokes_per_step >= 1 && strokes_per_step <= Self::MOST_STROKES_PER_STEP {
            Some(Self {
                inverted,
                strokes_per_step,
                haptic,
                accelerates: false,
            })
        } else {
            None
        }
    }

    #[must_use]
    pub const fn inverted(self) -> bool {
        self.inverted
    }

    #[must_use]
    pub const fn strokes_per_step(self) -> u8 {
        self.strokes_per_step
    }

    #[must_use]
    pub const fn haptic(self) -> bool {
        self.haptic
    }

    #[must_use]
    pub const fn accelerated(mut self) -> Self {
        self.accelerates = true;
        self
    }

    #[must_use]
    pub const fn accelerates(self) -> bool {
        self.accelerates
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layer {
    name: Name,
    icon: Icon,
    feel: KnobFeel,
    temporary: bool,
    bindings: [Action; Trigger::COUNT],
    channel: Channel,
}

impl Layer {
    #[must_use]
    pub fn works_without_report_host(&self) -> bool {
        self.bindings
            .iter()
            .any(|action| matches!(action, Action::Assistant(_)))
    }

    #[must_use]
    pub const fn new(name: Name) -> Self {
        Self {
            name,
            icon: Icon::Info,
            feel: KnobFeel::PLAIN,
            temporary: false,
            bindings: [Action::None; Trigger::COUNT],
            channel: Channel::FIRST,
        }
    }

    #[must_use]
    pub const fn with_channel(mut self, channel: Channel) -> Self {
        self.channel = channel;
        self
    }

    #[must_use]
    pub const fn channel(&self) -> Channel {
        self.channel
    }

    #[must_use]
    pub const fn bind(mut self, trigger: Trigger, action: Action) -> Self {
        self.bindings[trigger.index()] = action;
        self
    }

    #[must_use]
    pub const fn with_feel(mut self, feel: KnobFeel) -> Self {
        self.feel = feel;
        self
    }

    #[must_use]
    pub const fn with_icon(mut self, icon: Icon) -> Self {
        self.icon = icon;
        self
    }

    #[must_use]
    pub const fn icon(&self) -> Icon {
        self.icon
    }

    #[must_use]
    pub const fn temporary(mut self) -> Self {
        self.temporary = true;
        self
    }

    #[must_use]
    pub const fn action(&self, trigger: Trigger) -> Action {
        self.bindings[trigger.index()]
    }

    #[must_use]
    pub const fn name(&self) -> Name {
        self.name
    }

    #[must_use]
    pub const fn feel(&self) -> KnobFeel {
        self.feel
    }

    #[must_use]
    pub fn turns_volume(&self) -> bool {
        [
            Trigger::Clockwise,
            Trigger::Counterclockwise,
            Trigger::HeldClockwise,
            Trigger::HeldCounterclockwise,
        ]
        .into_iter()
        .any(|trigger| {
            matches!(
                self.action(trigger),
                Action::Consumer(ConsumerUsage::VOLUME_INCREMENT | ConsumerUsage::VOLUME_DECREMENT)
            )
        })
    }

    #[must_use]
    pub const fn is_temporary(&self) -> bool {
        self.temporary
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Macro {
    steps: [Option<Report>; Macro::STEPS],
}

impl Macro {
    pub const STEPS: usize = 8;

    #[must_use]
    pub fn new(presses: &[Report]) -> Option<Self> {
        if presses.is_empty() || presses.iter().any(|press| press.is_released()) {
            return None;
        }
        let mut steps = [None; Self::STEPS];
        if presses.len() > steps.len() {
            return None;
        }
        for (step, press) in steps.iter_mut().zip(presses) {
            *step = Some(*press);
        }
        Some(Self { steps })
    }

    pub fn presses(&self) -> impl Iterator<Item = Report> + '_ {
        self.steps.iter().flatten().copied()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoftKey {
    name: Name,
    icon: Icon,
    action: Action,
}

impl SoftKey {
    #[must_use]
    pub const fn new(name: Name, icon: Icon, action: Action) -> Self {
        Self { name, icon, action }
    }

    #[must_use]
    pub const fn name(&self) -> Name {
        self.name
    }

    #[must_use]
    pub const fn icon(&self) -> Icon {
        self.icon
    }

    #[must_use]
    pub const fn action(&self) -> Action {
        self.action
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Page {
    name: Name,
    keys: [Option<SoftKey>; Page::KEYS],
}

impl Page {
    pub const KEYS: usize = 5;

    #[must_use]
    pub const fn new(name: Name, keys: &[SoftKey]) -> Option<Self> {
        if keys.is_empty() || keys.len() > Self::KEYS {
            return None;
        }
        let mut held = [None; Self::KEYS];
        let mut index = 0;
        while index < keys.len() {
            held[index] = Some(keys[index]);
            index += 1;
        }
        Some(Self { name, keys: held })
    }

    #[must_use]
    pub const fn name(&self) -> Name {
        self.name
    }

    #[must_use]
    pub fn key(&self, index: u8) -> Option<&SoftKey> {
        self.keys.get(usize::from(index))?.as_ref()
    }

    #[must_use]
    pub fn key_count(&self) -> u8 {
        u8::try_from(self.keys.iter().flatten().count()).unwrap_or(u8::MAX)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionFault {
    Layer(u8),
    Macro(u8),
    EmptyStroke,
    Unheld,
    Unstepped,
    Slot(u8),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileFault {
    NoLayer,
    TooManyLayers,
    TooManyMacros,
    TooManyPages,
    Key {
        page: u8,
        key: u8,
        fault: ActionFault,
    },
    HomeLayer {
        home: u8,
    },
    LayerReference {
        layer: u8,
        trigger: Trigger,
        target: u8,
    },
    MacroReference {
        layer: u8,
        trigger: Trigger,
        target: u8,
    },
    EmptyStroke {
        layer: u8,
        trigger: Trigger,
    },
    Unheld {
        layer: u8,
        trigger: Trigger,
    },
    Unstepped {
        layer: u8,
        trigger: Trigger,
    },
    SlotReference {
        layer: u8,
        trigger: Trigger,
        slot: u8,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Profile {
    name: Name,
    layers: [Option<Layer>; Profile::LAYERS],
    macros: [Option<Macro>; Profile::MACROS],
    pages: [Option<Page>; Profile::PAGES],
    home: u8,
}

const fn filled<T>(items: &[Option<T>]) -> usize {
    let mut count = 0;
    let mut rest = items;
    while let [Some(_), later @ ..] = rest {
        count += 1;
        rest = later;
    }
    count
}

impl Profile {
    pub const LAYERS: usize = 8;
    pub const MACROS: usize = 8;
    pub const PAGES: usize = 4;

    pub const fn with_pages(self, pages: &[Page]) -> Result<Self, ProfileFault> {
        if pages.len() > Self::PAGES {
            return Err(ProfileFault::TooManyPages);
        }
        let mut held = [None; Self::PAGES];
        let mut index = 0;
        while index < pages.len() {
            held[index] = Some(pages[index]);
            index += 1;
        }
        Self::assemble(self.name, self.layers, self.macros, held, self.home)
    }

    const fn unfit(
        action: Action,
        layer_count: usize,
        macro_count: usize,
        held: bool,
        stepped: bool,
    ) -> Option<ActionFault> {
        match action {
            Action::Hold(_) if !held => Some(ActionFault::Unheld),
            Action::Midi(MidiAction::Relative { .. }) if !stepped => Some(ActionFault::Unstepped),
            Action::Layer(LayerChange::To(target)) if target as usize >= layer_count => {
                Some(ActionFault::Layer(target))
            }
            Action::Macro(target) if target as usize >= macro_count => {
                Some(ActionFault::Macro(target))
            }
            Action::Profile(ProfileChange::To(slot)) if slot as usize >= crate::profile::SLOTS => {
                Some(ActionFault::Slot(slot))
            }
            Action::Keys(report) if Report::Keyboard(report).is_released() => {
                Some(ActionFault::EmptyStroke)
            }
            Action::Pointer(report) if Report::Pointer(report).is_released() => {
                Some(ActionFault::EmptyStroke)
            }
            Action::None
            | Action::Consumer(_)
            | Action::Keys(_)
            | Action::Pointer(_)
            | Action::Macro(_)
            | Action::Layer(_)
            | Action::Profile(_)
            | Action::Hold(_)
            | Action::Host(_)
            | Action::Assistant(_)
            | Action::Midi(_) => None,
        }
    }

    #[must_use]
    pub fn page(&self, index: u8) -> Option<&Page> {
        self.pages.get(usize::from(index))?.as_ref()
    }

    #[must_use]
    pub fn page_count(&self) -> u8 {
        u8::try_from(self.pages.iter().flatten().count()).unwrap_or(u8::MAX)
    }

    #[must_use]
    pub fn has_more_pages(&self) -> bool {
        self.page_count() > 1
    }

    pub const fn new(
        name: Name,
        layers: &[Layer],
        macros: &[Macro],
        home: u8,
    ) -> Result<Self, ProfileFault> {
        if layers.len() > Self::LAYERS {
            return Err(ProfileFault::TooManyLayers);
        }
        if macros.len() > Self::MACROS {
            return Err(ProfileFault::TooManyMacros);
        }
        let mut held_layers = [None; Self::LAYERS];
        let mut place = 0;
        let mut rest = layers;
        while let [layer, later @ ..] = rest {
            held_layers[place] = Some(*layer);
            place += 1;
            rest = later;
        }
        let mut held_macros = [None; Self::MACROS];
        let mut place = 0;
        let mut rest = macros;
        while let [held, later @ ..] = rest {
            held_macros[place] = Some(*held);
            place += 1;
            rest = later;
        }
        Self::assemble(name, held_layers, held_macros, [None; Self::PAGES], home)
    }

    pub(crate) const fn assemble(
        name: Name,
        layers: [Option<Layer>; Self::LAYERS],
        macros: [Option<Macro>; Self::MACROS],
        pages: [Option<Page>; Self::PAGES],
        home: u8,
    ) -> Result<Self, ProfileFault> {
        let layer_count = filled(&layers);
        let macro_count = filled(&macros);
        if layer_count == 0 {
            return Err(ProfileFault::NoLayer);
        }
        if home as usize >= layer_count {
            return Err(ProfileFault::HomeLayer { home });
        }
        let mut index = 0;
        while index < layer_count {
            let mut slot = 0;
            while let (Some(layer), true) = (&layers[index], slot < Trigger::COUNT) {
                let trigger = Trigger::ALL[slot];
                match Self::unfit(
                    layer.action(trigger),
                    layer_count,
                    macro_count,
                    trigger.is_held(),
                    trigger.is_step(),
                ) {
                    Some(ActionFault::Layer(target)) => {
                        return Err(ProfileFault::LayerReference {
                            layer: index as u8,
                            trigger,
                            target,
                        });
                    }
                    Some(ActionFault::Macro(target)) => {
                        return Err(ProfileFault::MacroReference {
                            layer: index as u8,
                            trigger,
                            target,
                        });
                    }
                    Some(ActionFault::EmptyStroke) => {
                        return Err(ProfileFault::EmptyStroke {
                            layer: index as u8,
                            trigger,
                        });
                    }
                    Some(ActionFault::Unheld) => {
                        return Err(ProfileFault::Unheld {
                            layer: index as u8,
                            trigger,
                        });
                    }
                    Some(ActionFault::Unstepped) => {
                        return Err(ProfileFault::Unstepped {
                            layer: index as u8,
                            trigger,
                        });
                    }
                    Some(ActionFault::Slot(slot)) => {
                        return Err(ProfileFault::SlotReference {
                            layer: index as u8,
                            trigger,
                            slot,
                        });
                    }
                    None => {}
                }
                slot += 1;
            }
            index += 1;
        }
        let mut page = 0;
        while page < Self::PAGES {
            let mut key = 0;
            while let (Some(held), true) = (&pages[page], key < Page::KEYS) {
                if let Some(soft) = &held.keys[key]
                    && let Some(fault) =
                        Self::unfit(soft.action, layer_count, macro_count, false, false)
                {
                    return Err(ProfileFault::Key {
                        page: page as u8,
                        key: key as u8,
                        fault,
                    });
                }
                key += 1;
            }
            page += 1;
        }
        Ok(Self {
            name,
            layers,
            macros,
            pages,
            home,
        })
    }

    #[must_use]
    pub const fn name(&self) -> Name {
        self.name
    }

    #[must_use]
    pub fn layer(&self, index: u8) -> Option<&Layer> {
        self.layers.get(usize::from(index))?.as_ref()
    }

    #[must_use]
    pub fn layer_count(&self) -> u8 {
        u8::try_from(self.layers.iter().flatten().count()).unwrap_or(u8::MAX)
    }

    #[must_use]
    pub const fn home(&self) -> u8 {
        self.home
    }

    #[must_use]
    pub fn macro_at(&self, index: u8) -> Option<&Macro> {
        self.macros.get(usize::from(index))?.as_ref()
    }

    #[must_use]
    pub fn macro_count(&self) -> u8 {
        u8::try_from(self.macros.iter().flatten().count()).unwrap_or(u8::MAX)
    }

    #[must_use]
    pub fn changed(&self, current: u8, change: LayerChange) -> u8 {
        let count = self.layer_count();
        let target = match change {
            LayerChange::To(target) => target,
            LayerChange::Next | LayerChange::Previous if current >= count => self.home,
            LayerChange::Next => current.wrapping_add(1) % count.max(1),
            LayerChange::Previous => current.checked_sub(1).unwrap_or(count.saturating_sub(1)),
        };
        if target < count { target } else { self.home }
    }
}
