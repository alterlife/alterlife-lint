use tree_sitter::Node;

use crate::parsers::is_comment_kind;
use crate::parsers::rust::{is_test_module, is_test_module_attribute};

const HEX_DIGITS: &[u8; 16] = b"0123456789abcdef";

const SHA256_INIT: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

const SHA256_ROUND_CONSTANTS: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

/// Incremental SHA-256 hasher (FIPS 180-4) using only safe Rust.
pub struct Sha256 {
    state: [u32; 8],
    buffer: [u8; 64],
    buffer_len: usize,
    total_len: u64,
}

impl Sha256 {
    pub fn new() -> Self {
        Self {
            state: SHA256_INIT,
            buffer: [0u8; 64],
            buffer_len: 0,
            total_len: 0,
        }
    }

    pub fn update(&mut self, input_bytes: &[u8]) {
        self.total_len = self.total_len.wrapping_add(input_bytes.len() as u64);
        let mut offset = 0usize;
        if self.buffer_len > 0 {
            let take = (64 - self.buffer_len).min(input_bytes.len());
            self.buffer[self.buffer_len..self.buffer_len + take]
                .copy_from_slice(&input_bytes[..take]);
            self.buffer_len += take;
            offset += take;
            if self.buffer_len == 64 {
                let block = self.buffer;
                compress_block(&mut self.state, &block);
                self.buffer_len = 0;
            }
        }
        while offset + 64 <= input_bytes.len() {
            let mut block = [0u8; 64];
            block.copy_from_slice(&input_bytes[offset..offset + 64]);
            compress_block(&mut self.state, &block);
            offset += 64;
        }
        let remaining = input_bytes.len() - offset;
        if remaining > 0 {
            self.buffer[..remaining].copy_from_slice(&input_bytes[offset..]);
            self.buffer_len = remaining;
        }
    }

    pub fn finalize_hex(mut self) -> String {
        let total_bits = self.total_len.wrapping_mul(8);
        self.update(&[0x80]);
        if self.buffer_len > 56 {
            let pad = [0u8; 64];
            self.update(&pad[..(64 - self.buffer_len)]);
        }
        let zero_pad = [0u8; 56];
        self.update(&zero_pad[..(56 - self.buffer_len)]);
        self.update(&total_bits.to_be_bytes());
        encode_state_hex(&self.state)
    }
}

fn encode_state_hex(state: &[u32; 8]) -> String {
    let mut output = String::with_capacity(64);
    for word in state {
        for byte in word.to_be_bytes() {
            output.push(HEX_DIGITS[usize::from(byte >> 4)] as char);
            output.push(HEX_DIGITS[usize::from(byte & 0x0f)] as char);
        }
    }
    output
}

fn expand_schedule(block: &[u8; 64]) -> [u32; 64] {
    let mut schedule = [0u32; 64];
    let (words, _) = block.as_chunks::<4>();
    for (slot, chunk) in schedule.iter_mut().take(16).zip(words) {
        *slot = u32::from_be_bytes(*chunk);
    }
    for word_index in 16..64 {
        let previous_small = schedule[word_index - 15];
        let previous_large = schedule[word_index - 2];
        let small_zero = previous_small.rotate_right(7)
            ^ previous_small.rotate_right(18)
            ^ (previous_small >> 3);
        let small_one = previous_large.rotate_right(17)
            ^ previous_large.rotate_right(19)
            ^ (previous_large >> 10);
        schedule[word_index] = schedule[word_index - 16]
            .wrapping_add(small_zero)
            .wrapping_add(schedule[word_index - 7])
            .wrapping_add(small_one);
    }
    schedule
}

fn compress_block(state: &mut [u32; 8], block: &[u8; 64]) {
    let schedule = expand_schedule(block);
    let mut working = *state;
    for round in 0..64 {
        let sigma_one =
            working[4].rotate_right(6) ^ working[4].rotate_right(11) ^ working[4].rotate_right(25);
        let choice = (working[4] & working[5]) ^ (!working[4] & working[6]);
        let mix_primary = working[7]
            .wrapping_add(sigma_one)
            .wrapping_add(choice)
            .wrapping_add(SHA256_ROUND_CONSTANTS[round])
            .wrapping_add(schedule[round]);
        let sigma_zero =
            working[0].rotate_right(2) ^ working[0].rotate_right(13) ^ working[0].rotate_right(22);
        let majority =
            (working[0] & working[1]) ^ (working[0] & working[2]) ^ (working[1] & working[2]);
        let mix_secondary = sigma_zero.wrapping_add(majority);
        working[7] = working[6];
        working[6] = working[5];
        working[5] = working[4];
        working[4] = working[3].wrapping_add(mix_primary);
        working[3] = working[2];
        working[2] = working[1];
        working[1] = working[0];
        working[0] = mix_primary.wrapping_add(mix_secondary);
    }
    for lane in 0..8 {
        state[lane] = state[lane].wrapping_add(working[lane]);
    }
}

pub fn hash_tagged_bytes(hasher: &mut Sha256, tag: u8, bytes: &[u8]) {
    hasher.update(&[tag]);
    hasher.update(&(bytes.len() as u64).to_be_bytes());
    hasher.update(bytes);
}

pub fn hash_ast_node(node: Node<'_>, bytes: &[u8], skip_rust_tests: bool) -> String {
    let mut hasher = Sha256::new();
    hash_ast_node_into(node, bytes, skip_rust_tests, &mut hasher);
    hasher.finalize_hex()
}

pub fn hash_symbol_node(node: Node<'_>, bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    if let Some(parent) = node
        .parent()
        .filter(|parent| parent.kind() == "decorated_definition")
    {
        hash_ast_node_into(parent, bytes, false, &mut hasher);
        return hasher.finalize_hex();
    }
    hash_preceding_rust_attributes(node, bytes, &mut hasher);
    hash_enclosing_script_modifiers(node, bytes, &mut hasher);
    hash_ast_node_into(node, bytes, false, &mut hasher);
    hasher.finalize_hex()
}

fn hash_preceding_rust_attributes(node: Node<'_>, bytes: &[u8], hasher: &mut Sha256) {
    let mut attributes = Vec::new();
    let mut previous = node.prev_sibling();
    while let Some(sibling) = previous {
        if is_comment_kind(sibling.kind()) {
            previous = sibling.prev_sibling();
            continue;
        }
        if sibling.kind() != "attribute_item" {
            break;
        }
        attributes.push(sibling);
        previous = sibling.prev_sibling();
    }
    for attribute in attributes.into_iter().rev() {
        hash_ast_node_into(attribute, bytes, false, hasher);
    }
}

fn hash_enclosing_script_modifiers(node: Node<'_>, bytes: &[u8], hasher: &mut Sha256) {
    let binding_declaration = node.parent().filter(|parent| {
        matches!(
            parent.kind(),
            "lexical_declaration" | "variable_declaration"
        )
    });
    let anchor = binding_declaration.unwrap_or(node);
    if let Some(wrapper) = anchor
        .parent()
        .filter(|parent| matches!(parent.kind(), "export_statement" | "ambient_declaration"))
    {
        hash_prefix_children(wrapper, anchor.start_byte(), bytes, hasher);
    }
    if let Some(declaration) = binding_declaration {
        let mut cursor = declaration.walk();
        let before_byte = declaration
            .children(&mut cursor)
            .find(|child| child.kind() == "variable_declarator")
            .map_or(node.start_byte(), |first| first.start_byte());
        hash_prefix_children(declaration, before_byte, bytes, hasher);
    }
}

fn hash_prefix_children(parent: Node<'_>, before_byte: usize, bytes: &[u8], hasher: &mut Sha256) {
    let mut cursor = parent.walk();
    for child in parent.children(&mut cursor) {
        if child.start_byte() >= before_byte {
            break;
        }
        hash_ast_node_into(child, bytes, false, hasher);
    }
}

pub fn hash_ast_node_into(
    node: Node<'_>,
    bytes: &[u8],
    skip_rust_tests: bool,
    hasher: &mut Sha256,
) {
    if is_comment_kind(node.kind()) {
        return;
    }
    if skip_rust_tests && is_skipped_rust_test_node(node, bytes) {
        return;
    }
    hash_tagged_bytes(hasher, b'(', node.kind().as_bytes());
    if node.child_count() == 0 {
        if node.parent().is_some() {
            let text = node.utf8_text(bytes).unwrap_or("");
            if !text.is_empty() {
                hash_tagged_bytes(hasher, b'=', text.as_bytes());
            }
        }
    } else {
        hash_node_children_with_gaps(node, bytes, skip_rust_tests, hasher);
    }
    hasher.update(b")");
}

fn hash_node_children_with_gaps(
    node: Node<'_>,
    bytes: &[u8],
    skip_rust_tests: bool,
    hasher: &mut Sha256,
) {
    let verbatim_gaps = is_whitespace_sensitive_node(node.kind());
    let mut cursor_byte = node.start_byte();
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        if child.start_byte() > cursor_byte {
            if let Some(gap) = bytes.get(cursor_byte..child.start_byte()) {
                hash_gap_bytes(hasher, gap, verbatim_gaps);
            }
        }
        cursor_byte = cursor_byte.max(child.end_byte());
        hash_ast_node_into(child, bytes, skip_rust_tests, hasher);
    }
    if node.end_byte() > cursor_byte {
        if let Some(gap) = bytes.get(cursor_byte..node.end_byte()) {
            hash_gap_bytes(hasher, gap, verbatim_gaps);
        }
    }
}

fn hash_gap_bytes(hasher: &mut Sha256, gap: &[u8], verbatim: bool) {
    if verbatim {
        hash_tagged_bytes(hasher, b'=', gap);
        return;
    }
    for segment in gap
        .split(u8::is_ascii_whitespace)
        .filter(|slice| !slice.is_empty())
    {
        hash_tagged_bytes(hasher, b'=', segment);
    }
}

fn is_whitespace_sensitive_node(kind: &str) -> bool {
    matches!(
        kind,
        "string_content"
            | "string_fragment"
            | "template_chars"
            | "regex_pattern"
            | "format_specifier"
    )
}

fn is_skipped_rust_test_node(node: Node<'_>, bytes: &[u8]) -> bool {
    is_test_module(node, bytes) || is_test_module_attribute(node, bytes)
}

#[cfg(test)]
#[path = "ast_hash_test.rs"]
mod tests;
