#![expect(
    unsafe_code,
    reason = "UIKit is reached through objc2, whose unsafe calls live only here"
)]
pub(crate) mod ios;
