//! Enums whose values are written as words: strum's derives make the words from the variants' names, and
//! `words!` gives each the same few ways to use them.

/// For an enum that derives strum's `IntoStaticStr`, `EnumString`, `VariantArray` and `VariantNames`:
/// `word`, `parse`, every value, every word, and `Display` as its word. One that nothing outside its module
/// uses names which of `ALL`, `WORDS` and `parse` it needs.
macro_rules! words {
    ($name:ident) => {
        words!($name: ALL, WORDS, parse);
    };
    ($name:ident: $($what:ident),+) => {
        impl $name {
            $(words!(@ $what $name);)+

            /// As it's written.
            pub fn word(self) -> &'static str {
                self.into()
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.pad(self.word())
            }
        }
    };
    (@ ALL $name:ident) => {
        /// Every one, in the order they're declared.
        pub const ALL: &'static [$name] = <$name as ::strum::VariantArray>::VARIANTS;
    };
    (@ WORDS $name:ident) => {
        /// Every one's word, in the same order.
        pub const WORDS: &'static [&'static str] = <$name as ::strum::VariantNames>::VARIANTS;
    };
    (@ parse $name:ident) => {
        /// The one this word is, written exactly so.
        pub fn parse(word: &str) -> Option<$name> {
            word.parse().ok()
        }
    };
}
