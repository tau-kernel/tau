use core::fmt::{self, Formatter};

/// A formatter that takes the given function and calls it with Display and Debug implementations.
#[derive(PartialEq, Eq)]
pub struct InlineFormatter<F: FnOnce(&mut Formatter) -> fmt::Result + Copy>(F);

impl<F> fmt::Debug for InlineFormatter<F>
where
    F: FnOnce(&mut Formatter) -> fmt::Result + Copy,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        (self.0)(f)
    }
}

impl<F> fmt::Display for InlineFormatter<F>
where
    F: FnOnce(&mut Formatter) -> fmt::Result + Copy,
{
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        (self.0)(f)
    }
}

/// Returns a formatter that formats the given byte array in hex.
pub fn hex<'a>(data: &'a [u8], uppercase: bool) -> impl fmt::Debug + fmt::Display + 'a {
    InlineFormatter(move |f| {
        for byte in data {
            if uppercase {
                write!(f, "{:02X}", byte)?;
            } else {
                write!(f, "{:02x}", byte)?;
            }
        }
        Ok(())
    })
}
