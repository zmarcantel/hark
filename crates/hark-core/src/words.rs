//! Enums whose values are written as words: strum's derives make the words from the variants' names, and
//! `words!` gives each the same few ways to use them.

/// For an enum that derives strum's `IntoStaticStr`, `EnumString`, `VariantArray` and `VariantNames`:
/// `word`, `parse`, every value, every word, and `Display` as its word.
macro_rules! words {
    ($name:ident) => {
        #[allow(dead_code, reason = "not every one of these needs all of them")]
        impl $name {
            /// Every one, in the order they're declared.
            pub const ALL: &'static [$name] = <$name as ::strum::VariantArray>::VARIANTS;
            /// Every one's word, in the same order.
            pub const WORDS: &'static [&'static str] = <$name as ::strum::VariantNames>::VARIANTS;

            /// As it's written.
            pub fn word(self) -> &'static str {
                self.into()
            }

            /// The one this word is, written exactly so.
            pub fn parse(word: &str) -> Option<$name> {
                word.parse().ok()
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.pad(self.word())
            }
        }
    };
}
