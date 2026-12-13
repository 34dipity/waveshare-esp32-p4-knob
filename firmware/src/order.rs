use p4knob_bsp::order::Offer;
use std::sync::mpsc::{SyncSender, TrySendError};

pub fn offer<T>(orders: Option<&SyncSender<T>>, order: T) -> Offer<T> {
    match orders.map(|orders| orders.try_send(order)) {
        Some(Ok(())) => Offer::Taken,
        Some(Err(TrySendError::Full(order))) => Offer::Full(order),
        Some(Err(TrySendError::Disconnected(_))) | None => Offer::Gone,
    }
}
