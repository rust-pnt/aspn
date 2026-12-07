use crate::{IcdEnum, Message, MessageType, TypeHeader, TypeIntegrity, TypeTimestamp, Validate};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Category {
    Metadata,
    Measurement,
    /// A `type_*` definition.
    Type,
}

/// An ICD definition: every message, and every `type_*` component.
pub trait IcdDefinition {
    /// For example `measurement_position`.
    const ICD_NAME: &'static str;

    const CATEGORY: Category;
}

/// One ASPN message: a measurement or a metadata record.
pub trait AspnMessage:
    IcdDefinition + Validate + Into<Message> + TryFrom<Message, Error = Message> + Sized
{
    const MESSAGE_TYPE: MessageType;

    /// A metadata record has it in its `type_metadataheader`.
    fn header(&self) -> &TypeHeader;

    fn time_of_validity(&self) -> TypeTimestamp;
}

pub trait WithIntegrity: AspnMessage {
    fn integrity(&self) -> &[TypeIntegrity];
}

/// A message with an error model other than zero-mean additive white Gaussian
/// noise.
pub trait WithErrorModel: AspnMessage {
    /// Each message has an enum of its own.
    type Model: IcdEnum;

    fn error_model(&self) -> Self::Model;

    /// The parameters of the model, in the order the ICD gives for it.
    fn error_model_params(&self) -> &[f64];
}
