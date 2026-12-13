#[derive(Debug, PartialEq, Eq)]
pub enum Offer<T> {
    Taken,
    Full(T),
    Gone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placed {
    Queued,
    Held,
    Dropped,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Held<T>(Option<T>);

impl<T> Held<T> {
    #[must_use]
    pub const fn new() -> Self {
        Self(None)
    }

    pub fn order(&mut self, order: T, offer: impl FnOnce(T) -> Offer<T>) -> Placed {
        self.0 = None;
        self.place(order, offer)
    }

    pub fn retry(&mut self, offer: impl FnOnce(T) -> Offer<T>) -> Option<Placed> {
        let order = self.0.take()?;
        Some(self.place(order, offer))
    }

    pub fn clear(&mut self) {
        self.0 = None;
    }

    #[must_use]
    pub const fn holds(&self) -> bool {
        self.0.is_some()
    }

    fn place(&mut self, order: T, offer: impl FnOnce(T) -> Offer<T>) -> Placed {
        match offer(order) {
            Offer::Taken => Placed::Queued,
            Offer::Full(order) => {
                self.0 = Some(order);
                Placed::Held
            }
            Offer::Gone => Placed::Dropped,
        }
    }
}

impl<T> Default for Held<T> {
    fn default() -> Self {
        Self::new()
    }
}
