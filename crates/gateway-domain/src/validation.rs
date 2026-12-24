//! Shared validation primitives for the provider-independent domain model.

use std::{error::Error, fmt};

/// The maximum length of a domain identifier, in Unicode scalar values.
pub const MAX_IDENTIFIER_LENGTH: usize = 128;

/// The maximum length of required textual domain values, in Unicode scalar values.
pub const MAX_TEXT_LENGTH: usize = 16_384;

/// The reason a domain value was rejected during validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    /// A required textual value was empty or contained only whitespace.
    EmptyText { field: &'static str },
    /// A required textual value exceeded [`MAX_TEXT_LENGTH`].
    TextTooLong {
        field: &'static str,
        max_length: usize,
    },
    /// A required textual value contained a disallowed control character.
    ControlCharacter { field: &'static str },
    /// An identifier was empty or contained only whitespace.
    EmptyIdentifier,
    /// An identifier exceeded [`MAX_IDENTIFIER_LENGTH`].
    IdentifierTooLong { max_length: usize },
    /// An identifier contained a character outside the identifier alphabet.
    InvalidIdentifierCharacter { character: char },
    /// An identifier did not begin or end with an ASCII alphanumeric character.
    InvalidIdentifierBoundary,
    /// A schema version used the reserved zero major version.
    InvalidSchemaVersion,
    /// A schema version string was not in the supported `MAJOR.MINOR` form.
    InvalidSchemaVersionFormat,
    /// A value belongs to a schema version that this IR type does not support.
    UnsupportedSchemaVersion {
        expected: &'static str,
        actual: String,
    },
    /// A serialized value did not identify a known domain enum/state value.
    UnknownDomainValue { field: &'static str, value: String },
    /// A confidence value was not a finite number in the inclusive 0..=1 range.
    InvalidConfidence { field: &'static str },
    /// A state transition is not allowed by the domain lifecycle.
    InvalidStateTransition {
        state: &'static str,
        from: String,
        to: String,
    },
    /// A set of state values violates a cross-field domain invariant.
    InvalidStateCombination { reason: &'static str },
    /// A declarative value violates the finite CG-06 value contract.
    InvalidDeclarativeValue { reason: &'static str },
    /// A declarative condition is malformed or uses incompatible values.
    InvalidDeclarativeCondition { reason: &'static str },
    /// A declarative logical expression is malformed or exceeds supported depth.
    InvalidDeclarativeExpression { reason: &'static str },
    /// A declarative collection contains the same typed identity more than once.
    DuplicateDeclarativeIdentity { kind: &'static str, id: String },
    /// A declarative expression references an unknown typed identity.
    MissingDeclarativeIdentity { kind: &'static str, id: String },
    /// A descriptor requires at least one relationship in the named field.
    EmptyRelationship { field: &'static str },
    /// A relationship was listed more than once in the named field.
    DuplicateRelationship { field: &'static str },
    /// A relationship points back to the descriptor that owns it.
    SelfReference { field: &'static str },
    /// A capability was both allowed and denied by one policy.
    ConflictingRelationship { field: &'static str },
    /// A relationship graph contains a cycle where an acyclic graph is required.
    CircularRelationship { field: &'static str },
    /// A definition with this typed identifier was registered more than once.
    DuplicateDefinition { kind: &'static str, id: String },
    /// A relationship points to a definition that is not in the catalog.
    MissingDefinition { kind: &'static str, id: String },
}

impl fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyText { field } => write!(formatter, "{field} must not be empty"),
            Self::TextTooLong { field, max_length } => {
                write!(formatter, "{field} must not exceed {max_length} characters")
            }
            Self::ControlCharacter { field } => {
                write!(formatter, "{field} contains a disallowed control character")
            }
            Self::EmptyIdentifier => write!(formatter, "identifier must not be empty"),
            Self::IdentifierTooLong { max_length } => {
                write!(
                    formatter,
                    "identifier must not exceed {max_length} characters"
                )
            }
            Self::InvalidIdentifierCharacter { character } => {
                write!(
                    formatter,
                    "identifier contains invalid character {character:?}"
                )
            }
            Self::InvalidIdentifierBoundary => write!(
                formatter,
                "identifier must begin and end with an ASCII alphanumeric character"
            ),
            Self::InvalidSchemaVersion => {
                write!(
                    formatter,
                    "schema version major component must be greater than zero"
                )
            }
            Self::InvalidSchemaVersionFormat => {
                write!(formatter, "schema version must use MAJOR.MINOR format")
            }
            Self::UnsupportedSchemaVersion { expected, actual } => write!(
                formatter,
                "schema version {actual:?} is not supported; expected {expected}"
            ),
            Self::UnknownDomainValue { field, value } => {
                write!(formatter, "unknown {field} value {value:?}")
            }
            Self::InvalidConfidence { field } => {
                write!(formatter, "{field} must be a finite value between 0 and 1")
            }
            Self::InvalidStateTransition { state, from, to } => {
                write!(
                    formatter,
                    "invalid {state} transition from {from:?} to {to:?}"
                )
            }
            Self::InvalidStateCombination { reason } => {
                write!(formatter, "invalid state combination: {reason}")
            }
            Self::InvalidDeclarativeValue { reason } => {
                write!(formatter, "invalid declarative value: {reason}")
            }
            Self::InvalidDeclarativeCondition { reason } => {
                write!(formatter, "invalid declarative condition: {reason}")
            }
            Self::InvalidDeclarativeExpression { reason } => {
                write!(formatter, "invalid declarative expression: {reason}")
            }
            Self::DuplicateDeclarativeIdentity { kind, id } => {
                write!(formatter, "duplicate declarative {kind} identity {id:?}")
            }
            Self::MissingDeclarativeIdentity { kind, id } => {
                write!(formatter, "missing declarative {kind} identity {id:?}")
            }
            Self::EmptyRelationship { field } => {
                write!(formatter, "{field} must contain at least one reference")
            }
            Self::DuplicateRelationship { field } => {
                write!(formatter, "{field} must not contain duplicate references")
            }
            Self::SelfReference { field } => {
                write!(
                    formatter,
                    "{field} must not reference its owning definition"
                )
            }
            Self::ConflictingRelationship { field } => {
                write!(formatter, "{field} contains conflicting references")
            }
            Self::CircularRelationship { field } => {
                write!(formatter, "{field} must not contain circular references")
            }
            Self::DuplicateDefinition { kind, id } => {
                write!(
                    formatter,
                    "{kind} definition {id:?} is registered more than once"
                )
            }
            Self::MissingDefinition { kind, id } => {
                write!(formatter, "{kind} definition {id:?} is not registered")
            }
        }
    }
}

impl Error for ValidationError {}

/// A required human- or machine-readable text value.
///
/// Values must contain at least one non-whitespace character, may not exceed
/// [`MAX_TEXT_LENGTH`], and may not contain control characters other than
/// horizontal tab, line feed, or carriage return.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Ord, PartialOrd)]
pub struct NonEmptyText(String);

impl NonEmptyText {
    /// Creates a validated text value without changing its contents.
    pub fn new(value: impl Into<String>) -> Result<Self, ValidationError> {
        Self::new_for_field(value, "text")
    }

    /// Creates a validated text value and associates validation failures with
    /// the owning domain field.
    pub(crate) fn new_for_field(
        value: impl Into<String>,
        field: &'static str,
    ) -> Result<Self, ValidationError> {
        let value = value.into();

        if value.trim().is_empty() {
            return Err(ValidationError::EmptyText { field });
        }
        if value.chars().count() > MAX_TEXT_LENGTH {
            return Err(ValidationError::TextTooLong {
                field,
                max_length: MAX_TEXT_LENGTH,
            });
        }
        if value
            .chars()
            .any(|character| character.is_control() && !matches!(character, '\t' | '\n' | '\r'))
        {
            return Err(ValidationError::ControlCharacter { field });
        }

        Ok(Self(value))
    }

    /// Returns the validated text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Returns the owned text.
    #[must_use]
    pub fn into_inner(self) -> String {
        self.0
    }
}

impl AsRef<str> for NonEmptyText {
    fn as_ref(&self) -> &str {
        self.as_str()
    }
}

impl From<NonEmptyText> for String {
    fn from(value: NonEmptyText) -> Self {
        value.into_inner()
    }
}

impl TryFrom<String> for NonEmptyText {
    type Error = ValidationError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl TryFrom<&str> for NonEmptyText {
    type Error = ValidationError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::new(value)
    }
}

impl std::str::FromStr for NonEmptyText {
    type Err = ValidationError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::try_from(value)
    }
}

pub(crate) fn validate_identifier(value: impl Into<String>) -> Result<String, ValidationError> {
    let value = value.into();

    if value.trim().is_empty() {
        return Err(ValidationError::EmptyIdentifier);
    }
    if value.chars().count() > MAX_IDENTIFIER_LENGTH {
        return Err(ValidationError::IdentifierTooLong {
            max_length: MAX_IDENTIFIER_LENGTH,
        });
    }

    let mut characters = value.chars();
    let first = characters.next().ok_or(ValidationError::EmptyIdentifier)?;
    let last = value
        .chars()
        .next_back()
        .ok_or(ValidationError::EmptyIdentifier)?;
    if !first.is_ascii_alphanumeric() || !last.is_ascii_alphanumeric() {
        return Err(ValidationError::InvalidIdentifierBoundary);
    }
    for character in value.chars() {
        if !(character.is_ascii_alphanumeric() || matches!(character, '-' | '_' | '.')) {
            return Err(ValidationError::InvalidIdentifierCharacter { character });
        }
    }

    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_IDENTIFIER_LENGTH, MAX_TEXT_LENGTH, NonEmptyText, ValidationError, validate_identifier,
    };

    #[test]
    fn accepts_multiline_required_text() {
        let text = NonEmptyText::new("intent:\n\tinspect the repository").unwrap();

        assert_eq!(text.as_str(), "intent:\n\tinspect the repository");
    }

    #[test]
    fn rejects_empty_and_control_text() {
        assert!(matches!(
            NonEmptyText::new("  \n\t"),
            Err(ValidationError::EmptyText { .. })
        ));
        assert!(matches!(
            NonEmptyText::new("valid\0text"),
            Err(ValidationError::ControlCharacter { .. })
        ));
    }

    #[test]
    fn enforces_text_boundary() {
        assert!(NonEmptyText::new("x".repeat(MAX_TEXT_LENGTH)).is_ok());
        assert!(matches!(
            NonEmptyText::new("x".repeat(MAX_TEXT_LENGTH + 1)),
            Err(ValidationError::TextTooLong { .. })
        ));
    }

    #[test]
    fn validates_identifier_alphabet_and_boundaries() {
        assert!(validate_identifier("task-01.example".to_owned()).is_ok());
        assert!(matches!(
            validate_identifier("task name".to_owned()),
            Err(ValidationError::InvalidIdentifierCharacter { character: ' ' })
        ));
        assert!(matches!(
            validate_identifier("_task".to_owned()),
            Err(ValidationError::InvalidIdentifierBoundary)
        ));
        assert!(matches!(
            validate_identifier("x".repeat(MAX_IDENTIFIER_LENGTH + 1)),
            Err(ValidationError::IdentifierTooLong { .. })
        ));
    }

    #[test]
    fn formats_every_validation_error() {
        let errors = [
            ValidationError::EmptyText { field: "intent" },
            ValidationError::TextTooLong {
                field: "description",
                max_length: MAX_TEXT_LENGTH,
            },
            ValidationError::ControlCharacter { field: "query" },
            ValidationError::EmptyIdentifier,
            ValidationError::IdentifierTooLong {
                max_length: MAX_IDENTIFIER_LENGTH,
            },
            ValidationError::InvalidIdentifierCharacter { character: '/' },
            ValidationError::InvalidIdentifierBoundary,
            ValidationError::InvalidSchemaVersion,
            ValidationError::InvalidSchemaVersionFormat,
            ValidationError::UnknownDomainValue {
                field: "operating_mode",
                value: "UNKNOWN".to_owned(),
            },
            ValidationError::InvalidConfidence {
                field: "confidence",
            },
            ValidationError::InvalidStateTransition {
                state: "workflow",
                from: "COMPLETED".to_owned(),
                to: "RUNNING".to_owned(),
            },
            ValidationError::InvalidStateCombination {
                reason: "a completed workflow requires a passed gate",
            },
            ValidationError::InvalidDeclarativeValue {
                reason: "set elements must have one scalar type",
            },
            ValidationError::InvalidDeclarativeCondition {
                reason: "operator requires a value",
            },
            ValidationError::InvalidDeclarativeExpression {
                reason: "logical expression must not be empty",
            },
            ValidationError::DuplicateDeclarativeIdentity {
                kind: "condition",
                id: "condition-1".to_owned(),
            },
            ValidationError::MissingDeclarativeIdentity {
                kind: "condition",
                id: "missing".to_owned(),
            },
            ValidationError::EmptyRelationship { field: "skill_ids" },
            ValidationError::DuplicateRelationship { field: "skill_ids" },
            ValidationError::SelfReference {
                field: "dependencies",
            },
            ValidationError::ConflictingRelationship {
                field: "capability_ids",
            },
            ValidationError::CircularRelationship {
                field: "dependency_ids",
            },
            ValidationError::DuplicateDefinition {
                kind: "skill",
                id: "inspect".to_owned(),
            },
            ValidationError::MissingDefinition {
                kind: "policy",
                id: "missing".to_owned(),
            },
        ];

        assert!(errors.iter().all(|error| !error.to_string().is_empty()));
    }

    #[test]
    fn parsing_preserves_text_and_validation_errors() {
        for value in [
            "  first\n\tsecond  ",
            " \n\t",
            "invalid\0text",
            &"ü".repeat(MAX_TEXT_LENGTH),
            &"ü".repeat(MAX_TEXT_LENGTH + 1),
        ] {
            let expected = NonEmptyText::new(value);
            assert_eq!(NonEmptyText::try_from(value), expected);
            assert_eq!(value.parse::<NonEmptyText>(), expected);
        }
    }

    #[test]
    fn supports_text_conversion_traits_without_normalization() {
        let borrowed = NonEmptyText::try_from("borrowed").unwrap();
        assert_eq!(<NonEmptyText as AsRef<str>>::as_ref(&borrowed), "borrowed");
        assert_eq!(borrowed.clone().into_inner(), "borrowed");

        let owned = NonEmptyText::try_from(String::from("owned")).unwrap();
        let value: String = owned.clone().into();
        assert_eq!(value, "owned");
        assert_eq!(String::from(owned), "owned");
    }
}
