macro_rules! dump {
    ($w:ident: $($field:ident)*) => {
        $(writeln!($w, concat!(stringify!($field), " {:?}"), $field)?;)*
    };
}

pub(crate) use dump;
