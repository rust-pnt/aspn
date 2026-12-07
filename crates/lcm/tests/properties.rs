//! Each property, for each of the 65 ICD definitions. `aspn-gen` writes the
//! values in `support/generated.rs`.

#[macro_use]
mod support;

use aspn::*;
use aspn_lcm::{Codec, DecodeError, Fingerprint};
use proptest::prelude::*;
use support::{Arbitrary, Source};

fn entropy() -> impl Strategy<Value = Vec<u8>> {
    proptest::collection::vec(any::<u8>(), 0..2048)
}

macro_rules! properties {
    ($ty:ident, $module:ident) => {
        mod $module {
            use super::*;

            proptest! {
                /// A value that keeps the ICD rules encodes, and its payload
                /// decodes to it.
                #[test]
                fn a_valid_value_round_trips(bytes in entropy()) {
                    let value = $ty::arbitrary(&mut Source::consistent(&bytes));
                    prop_assert_eq!(value.validate(), Ok(()));

                    let payload = value.encode();
                    prop_assert!(payload.is_ok(), "{:?}", payload);
                    let payload = payload.unwrap();
                    prop_assert_eq!(value.encoded_len(), Ok(payload.len()));
                    prop_assert_eq!($ty::decode(&payload), Ok(value));
                }

                /// No prefix of a payload decodes.
                #[test]
                fn a_cut_payload_does_not_decode(bytes in entropy(), cut in any::<prop::sample::Index>()) {
                    let value = $ty::arbitrary(&mut Source::consistent(&bytes));
                    let payload = value.encode().unwrap();
                    let cut = cut.index(payload.len());
                    prop_assert!($ty::decode(&payload[..cut]).is_err());
                    prop_assert!($ty::decode_prefix(&payload[..cut]).is_err());
                }

                /// A value with any lengths and any floats either does not
                /// encode, or keeps the ICD rules and decodes to the same
                /// payload.
                #[test]
                fn a_value_that_encodes_is_valid(bytes in entropy()) {
                    let value = $ty::arbitrary(&mut Source::unconstrained(&bytes));
                    if let Ok(payload) = value.encode() {
                        prop_assert_eq!(value.validate(), Ok(()));
                        let decoded = $ty::decode(&payload);
                        prop_assert!(decoded.is_ok(), "{:?}", decoded);
                        // The bytes compare, because a NaN is not equal to
                        // itself.
                        prop_assert_eq!(decoded.unwrap().encode(), Ok(payload));
                    }
                }

                /// Bytes after the fingerprint decode or give an error, and a
                /// value that decodes keeps the ICD rules.
                #[test]
                fn any_bytes_decode_or_give_an_error(tail in entropy()) {
                    let mut payload = $ty::FINGERPRINT.to_be_bytes().to_vec();
                    payload.extend_from_slice(&tail);
                    match $ty::decode_prefix(&payload) {
                        Ok((value, used)) => {
                            prop_assert!(used <= payload.len());
                            prop_assert_eq!(value.validate(), Ok(()));
                        }
                        Err(DecodeError::FingerprintMismatch { .. }) => {
                            prop_assert!(false, "the fingerprint is the type's own");
                        }
                        Err(_) => {}
                    }
                }
            }
        }
    };
}

for_each_definition!(properties);

macro_rules! message_properties {
    ($ty:ident, $module:ident) => {
        mod $module {
            use super::*;

            proptest! {
                /// The payload of a message decodes as a `Message` of its
                /// type.
                #[test]
                fn a_message_decodes_by_its_fingerprint(bytes in entropy()) {
                    let value = $ty::arbitrary(&mut Source::consistent(&bytes));
                    let payload = value.encode().unwrap();

                    let message = Message::decode(&payload);
                    prop_assert_eq!(message.as_ref().map(Message::message_type), Ok($ty::MESSAGE_TYPE));
                    let message = message.unwrap();
                    prop_assert_eq!(message.encode(), Ok(payload));
                    prop_assert_eq!($ty::try_from(message), Ok(value));
                }
            }
        }
    };
}

mod envelope {
    use super::*;

    for_each_message!(message_properties);

    proptest! {
        #[test]
        fn any_bytes_decode_or_give_an_error(bytes in entropy()) {
            if let Ok(message) = Message::decode(&bytes) {
                prop_assert_eq!(message.validate(), Ok(()));
            }
        }
    }
}
