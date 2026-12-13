use device_preview::board::{Rig, fakes};
use device_runtime::ports::{BrokerStore, CredentialsStore, StoreFault};

#[test]
fn borrowed_stores_return_the_exact_bytes_lengths_and_errors() {
    let rig = Rig::new();
    let (board, _wires) = fakes(&rig);
    let mut record = [0; 8];
    assert_eq!(
        CredentialsStore::load(&&board.credentials, &mut record),
        Err(StoreFault)
    );
    assert_eq!(
        BrokerStore::load(&&board.brokers, &mut record),
        Err(StoreFault)
    );
    rig.credentials.put(b"abc");
    rig.brokers.put(b"wxyz");
    assert_eq!(
        CredentialsStore::load(&&board.credentials, &mut record),
        Ok(3)
    );
    assert_eq!(&record[..3], b"abc");
    assert_eq!(BrokerStore::load(&&board.brokers, &mut record), Ok(4));
    assert_eq!(&record[..4], b"wxyz");
    assert_eq!(
        CredentialsStore::load(&&board.credentials, &mut record[..2]),
        Err(StoreFault)
    );
    assert_eq!(
        BrokerStore::load(&&board.brokers, &mut record[..3]),
        Err(StoreFault)
    );
}
