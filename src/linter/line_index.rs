// SPDX-License-Identifier: MPL-2.0
/* This Source Code Form is subject to the terms of the Mozilla Public
License, v. 2.0. If a copy of the MPL was not distributed with this
file, You can obtain one at https://mozilla.org/MPL/2.0/. */

//! Translates byte offsets into 1-based line/column positions.

#[derive(Debug, Clone)]
pub struct LineIndex {
    line_starts: Vec<u32>,
    len: u32,
}

impl LineIndex {
    pub fn new(source: &str) -> Self {
        let mut line_starts = vec![0u32];
        for (offset, byte) in source.bytes().enumerate() {
            if byte == b'\n' {
                line_starts.push(offset as u32 + 1);
            }
        }
        Self { line_starts, len: source.len() as u32 }
    }

    pub fn line_column(&self, offset: u32) -> (u32, u32) {
        let offset = offset.min(self.len);
        let line = match self.line_starts.binary_search(&offset) {
            Ok(index) => index,
            Err(index) => index - 1,
        } as u32;
        let column = offset - self.line_starts[line as usize] + 1;
        (line + 1, column)
    }
}

#[cfg(test)]
mod tests {
    use super::LineIndex;

    #[test]
    fn one_based_positions() {
        let index = LineIndex::new("\tbar();\n\tbaz();");
        assert_eq!(index.line_column(1), (1, 2)); // `bar`
        assert_eq!(index.line_column(9), (2, 2)); // `baz`
    }

    #[test]
    fn clamps_out_of_bounds_offsets() {
        let index = LineIndex::new("ab");
        assert_eq!(index.line_column(100), (1, 3));
    }
}
