//! The operators of the language: lex.operators.set, in its order.

/// An operator. The program tree names operators with this type.
#[derive(Copy, Clone, PartialEq, Eq, Debug)]
pub enum Operator {
    // Arithmetic.
    Plus,
    Subtract,
    Multiply,
    Divide,
    IntDiv,
    Remainder,
    Power,
    // Concatenation.
    Concatenate,
    /// A blank between two terms.
    Blank,
    /// Two terms with nothing between them.
    Abuttal,
    // Comparison.
    Equal,
    BackslashEqual,
    GreaterThan,
    LessThan,
    GreaterThanEqual,
    LessThanEqual,
    LessThanGreaterThan,
    GreaterThanLessThan,
    BackslashGreaterThan,
    BackslashLessThan,
    // Strict comparison.
    StrictEqual,
    StrictBackslashEqual,
    StrictGreaterThan,
    StrictLessThan,
    StrictGreaterThanEqual,
    StrictLessThanEqual,
    StrictBackslashGreaterThan,
    StrictBackslashLessThan,
    // Logic.
    And,
    Or,
    Xor,
    Backslash,
}

impl Operator {
    /// The operator as a program writes it.
    pub fn spelling(self) -> &'static str {
        match self {
            Operator::Plus => "+",
            Operator::Subtract => "-",
            Operator::Multiply => "*",
            Operator::Divide => "/",
            Operator::IntDiv => "%",
            Operator::Remainder => "//",
            Operator::Power => "**",
            Operator::Concatenate => "||",
            Operator::Blank => " ",
            Operator::Abuttal => "",
            Operator::Equal => "=",
            Operator::BackslashEqual => "\\=",
            Operator::GreaterThan => ">",
            Operator::LessThan => "<",
            Operator::GreaterThanEqual => ">=",
            Operator::LessThanEqual => "<=",
            Operator::LessThanGreaterThan => "<>",
            Operator::GreaterThanLessThan => "><",
            Operator::BackslashGreaterThan => "\\>",
            Operator::BackslashLessThan => "\\<",
            Operator::StrictEqual => "==",
            Operator::StrictBackslashEqual => "\\==",
            Operator::StrictGreaterThan => ">>",
            Operator::StrictLessThan => "<<",
            Operator::StrictGreaterThanEqual => ">>=",
            Operator::StrictLessThanEqual => "<<=",
            Operator::StrictBackslashGreaterThan => "\\>>",
            Operator::StrictBackslashLessThan => "\\<<",
            Operator::And => "&",
            Operator::Or => "|",
            Operator::Xor => "&&",
            Operator::Backslash => "\\",
        }
    }
}
