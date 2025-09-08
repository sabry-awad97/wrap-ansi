//! # wrap-ansi
//!
//! A Rust library for wrapping text with ANSI escape sequence support.
//!
//! This library provides functionality to wrap text while preserving ANSI escape sequences
//! for colors, styles, and hyperlinks. It's a Rust port of the popular JavaScript
//! [wrap-ansi](https://github.com/chalk/wrap-ansi) library.
//!
//! ## Features
//!
//! - **ANSI-aware text wrapping**: Properly handles ANSI escape sequences for colors and styles
//! - **Hyperlink preservation**: Maintains clickable hyperlinks across line breaks
//! - **Unicode support**: Correctly handles fullwidth characters and surrogate pairs
//! - **Flexible wrapping modes**: Supports both hard and soft wrapping
//! - **Whitespace control**: Configurable trimming and word wrapping behavior
//!
//! ## Basic Usage
//!
//! ```rust
//! use wrap_ansi::{wrap_ansi, WrapOptions};
//!
//! // Basic text wrapping
//! let text = "The quick brown fox jumps over the lazy dog";
//! let wrapped = wrap_ansi(text, 20, None);
//! println!("{}", wrapped);
//!
//! // Wrapping with ANSI colors (colors will be preserved across lines)
//! let colored_text = "\u{001B}[31mThis is red text that will be wrapped\u{001B}[39m";
//! let wrapped_colored = wrap_ansi(colored_text, 15, None);
//! println!("{}", wrapped_colored);
//!
//! // Custom wrapping options
//! let options = WrapOptions {
//!     hard: true,        // Break long words
//!     trim: false,       // Preserve leading/trailing whitespace
//!     word_wrap: true,   // Enable word wrapping
//! };
//! let custom_wrapped = wrap_ansi(text, 10, Some(options));
//! ```
//!
//! ## Advanced Features
//!
//! ### Hard vs Soft Wrapping
//!
//! - **Soft wrapping** (default): Long words that exceed the column limit are moved to the next line
//! - **Hard wrapping**: Long words are broken at the column limit
//!
//! ### ANSI Escape Sequence Support
//!
//! The library correctly handles:
//! - Foreground colors (30-37, 90-97)
//! - Background colors (40-47, 100-107)
//! - Color resets (39, 49)
//! - Hyperlinks (OSC 8 sequences)
//! - Other SGR sequences
//!
//! ### Unicode Support
//!
//! - Fullwidth characters (CJK characters) are counted as 2 columns
//! - Unicode surrogate pairs are handled correctly
//! - Proper character boundary detection

#![deny(missing_docs)]
#![warn(clippy::all)]
#![warn(clippy::pedantic)]
#![warn(clippy::nursery)]

use ansi_escape_sequences::strip_ansi;
use regex::Regex;
use string_width::string_width;

/// ANSI SGR (Select Graphic Rendition) codes and escape sequences
mod ansi_codes {
    /// ANSI escape characters
    pub const ESCAPE_ESC: char = '\u{001B}';
    pub const ESCAPE_CSI: char = '\u{009B}';
    pub const ANSI_ESCAPE_BELL: char = '\u{0007}';
    pub const ANSI_CSI: &str = "[";
    pub const ANSI_SGR_TERMINATOR: char = 'm';
    pub const ANSI_ESCAPE_LINK: &str = "]8;;";

    // Foreground colors (standard)
    pub const FG_BLACK: u8 = 30;
    // pub const FG_RED: u8 = 31;
    // pub const FG_GREEN: u8 = 32;
    // pub const FG_YELLOW: u8 = 33;
    // pub const FG_BLUE: u8 = 34;
    // pub const FG_MAGENTA: u8 = 35;
    // pub const FG_CYAN: u8 = 36;
    pub const FG_WHITE: u8 = 37;
    pub const FG_RESET: u8 = 39;

    // Background colors (standard)
    pub const BG_BLACK: u8 = 40;
    // pub const BG_RED: u8 = 41;
    // pub const BG_GREEN: u8 = 42;
    // pub const BG_YELLOW: u8 = 43;
    // pub const BG_BLUE: u8 = 44;
    // pub const BG_MAGENTA: u8 = 45;
    // pub const BG_CYAN: u8 = 46;
    pub const BG_WHITE: u8 = 47;
    pub const BG_RESET: u8 = 49;

    // Bright foreground colors
    pub const FG_BRIGHT_BLACK: u8 = 90;
    // pub const FG_BRIGHT_RED: u8 = 91;
    // pub const FG_BRIGHT_GREEN: u8 = 92;
    // pub const FG_BRIGHT_YELLOW: u8 = 93;
    // pub const FG_BRIGHT_BLUE: u8 = 94;
    // pub const FG_BRIGHT_MAGENTA: u8 = 95;
    // pub const FG_BRIGHT_CYAN: u8 = 96;
    pub const FG_BRIGHT_WHITE: u8 = 97;

    // Bright background colors
    pub const BG_BRIGHT_BLACK: u8 = 100;
    // pub const BG_BRIGHT_RED: u8 = 101;
    // pub const BG_BRIGHT_GREEN: u8 = 102;
    // pub const BG_BRIGHT_YELLOW: u8 = 103;
    // pub const BG_BRIGHT_BLUE: u8 = 104;
    // pub const BG_BRIGHT_MAGENTA: u8 = 105;
    // pub const BG_BRIGHT_CYAN: u8 = 106;
    pub const BG_BRIGHT_WHITE: u8 = 107;

    // Ranges for easier checking
    pub const FG_STANDARD_RANGE: std::ops::RangeInclusive<u8> = FG_BLACK..=FG_WHITE;
    pub const BG_STANDARD_RANGE: std::ops::RangeInclusive<u8> = BG_BLACK..=BG_WHITE;
    pub const FG_BRIGHT_RANGE: std::ops::RangeInclusive<u8> = FG_BRIGHT_BLACK..=FG_BRIGHT_WHITE;
    pub const BG_BRIGHT_RANGE: std::ops::RangeInclusive<u8> = BG_BRIGHT_BLACK..=BG_BRIGHT_WHITE;
}

/// Error types for wrap-ansi operations
#[derive(Debug, thiserror::Error)]
pub enum WrapError {
    /// Column width must be greater than 0
    #[error("Column width must be greater than 0, got {0}")]
    InvalidColumnWidth(usize),
    /// Input string is too large to process safely
    #[error("Input string is too large: {0} characters (max: {1})")]
    InputTooLarge(usize, usize),
}

/// Classification of ANSI SGR codes for proper handling
#[derive(Debug, Clone, PartialEq)]
enum AnsiCodeType {
    /// Foreground color code
    Foreground(u8),
    /// Background color code
    Background(u8),
    /// Foreground color reset
    ForegroundReset,
    /// Background color reset
    BackgroundReset,
    /// Other SGR code (bold, italic, etc.)
    Other(u8),
}

/// Represents the current ANSI state while processing text
#[derive(Debug, Default, Clone)]
struct AnsiState {
    /// Current foreground color code
    foreground_code: Option<u8>,
    /// Current background color code
    background_code: Option<u8>,
    /// Current hyperlink URL
    hyperlink_url: Option<String>,
}

impl AnsiState {
    /// Reset the foreground color
    const fn reset_foreground(&mut self) {
        self.foreground_code = None;
    }

    /// Reset the background color
    const fn reset_background(&mut self) {
        self.background_code = None;
    }

    /// Close the current hyperlink
    #[allow(unused)]
    fn close_hyperlink(&mut self) {
        self.hyperlink_url = None;
    }

    /// Generate ANSI codes to apply before a newline (closing codes)
    fn apply_before_newline(&self) -> String {
        let mut result = String::new();

        if self.hyperlink_url.is_some() {
            result.push_str(&wrap_ansi_hyperlink(""));
        }
        if self.foreground_code.is_some() {
            result.push_str(&wrap_ansi_code(ansi_codes::FG_RESET));
        }
        if self.background_code.is_some() {
            result.push_str(&wrap_ansi_code(ansi_codes::BG_RESET));
        }

        result
    }

    /// Generate ANSI codes to apply after a newline (opening codes)
    fn apply_after_newline(&self) -> String {
        let mut result = String::new();

        if let Some(code) = self.foreground_code {
            result.push_str(&wrap_ansi_code(code));
        }
        if let Some(code) = self.background_code {
            result.push_str(&wrap_ansi_code(code));
        }
        if let Some(ref url) = self.hyperlink_url {
            result.push_str(&wrap_ansi_hyperlink(url));
        }

        result
    }

    /// Update state based on an ANSI code
    fn update_with_code(&mut self, code: u8) {
        match classify_ansi_code(code) {
            AnsiCodeType::Foreground(c) => self.foreground_code = Some(c),
            AnsiCodeType::Background(c) => self.background_code = Some(c),
            AnsiCodeType::ForegroundReset => self.reset_foreground(),
            AnsiCodeType::BackgroundReset => self.reset_background(),
            AnsiCodeType::Other(_) => {
                // Handle other codes as needed
                // For now, treat unknown codes as foreground for backward compatibility
                self.foreground_code = Some(code);
            }
        }
    }

    /// Update state with a hyperlink URL
    fn update_with_hyperlink(&mut self, url: &str) {
        self.hyperlink_url = if url.is_empty() {
            None
        } else {
            Some(url.to_string())
        };
    }
}

/// State machine for parsing ANSI escape sequences
#[derive(Debug, PartialEq)]
enum ParseState {
    /// Normal text processing
    Normal,
    /// Inside an escape sequence (after ESC)
    InEscape,
    /// Inside a CSI sequence (after ESC[)
    InCsi,
    /// Inside an OSC sequence (after ESC])
    InOsc,
}

/// ANSI escape sequence parser
struct AnsiParser {
    state: ParseState,
}

impl AnsiParser {
    /// Create a new ANSI parser
    const fn new() -> Self {
        Self {
            state: ParseState::Normal,
        }
    }

    /// Check if currently inside an ANSI sequence
    fn is_in_sequence(&self) -> bool {
        self.state != ParseState::Normal
    }

    /// Process a character and update parser state
    const fn process_char(&mut self, ch: char) {
        use ansi_codes::{ANSI_ESCAPE_BELL, ANSI_SGR_TERMINATOR, ESCAPE_ESC};

        match (&self.state, ch) {
            (ParseState::Normal, ESCAPE_ESC) => {
                self.state = ParseState::InEscape;
            }
            (ParseState::InEscape, '[') => {
                self.state = ParseState::InCsi;
            }
            (ParseState::InEscape, ']') => {
                self.state = ParseState::InOsc;
            }
            (ParseState::InCsi, ANSI_SGR_TERMINATOR) | (ParseState::InOsc, ANSI_ESCAPE_BELL) => {
                self.state = ParseState::Normal;
            }
            _ => {}
        }
    }
}

/// Classify an ANSI SGR code for proper handling
fn classify_ansi_code(code: u8) -> AnsiCodeType {
    use ansi_codes::{
        BG_BRIGHT_RANGE, BG_RESET, BG_STANDARD_RANGE, FG_BRIGHT_RANGE, FG_RESET, FG_STANDARD_RANGE,
    };

    match code {
        FG_RESET => AnsiCodeType::ForegroundReset,
        BG_RESET => AnsiCodeType::BackgroundReset,
        code if FG_STANDARD_RANGE.contains(&code) || FG_BRIGHT_RANGE.contains(&code) => {
            AnsiCodeType::Foreground(code)
        }
        code if BG_STANDARD_RANGE.contains(&code) || BG_BRIGHT_RANGE.contains(&code) => {
            AnsiCodeType::Background(code)
        }
        code => AnsiCodeType::Other(code),
    }
}

/// Configuration options for text wrapping behavior.
///
/// This struct controls various aspects of how text is wrapped, including
/// whitespace handling, word breaking, and wrapping modes.
///
/// # Examples
///
/// ```rust
/// use wrap_ansi::WrapOptions;
///
/// // Default options (soft wrap, trim whitespace, wrap words)
/// let default_opts = WrapOptions::default();
///
/// // Hard wrapping with no trimming
/// let hard_opts = WrapOptions {
///     hard: true,
///     trim: false,
///     word_wrap: true,
/// };
///
/// // Character-level wrapping (no word boundaries)
/// let char_opts = WrapOptions {
///     hard: false,
///     trim: true,
///     word_wrap: false,
/// };
/// ```
#[derive(Debug, Clone, Copy)]
pub struct WrapOptions {
    /// Whether to trim leading and trailing whitespace from wrapped lines.
    ///
    /// When `true` (default), leading and trailing spaces are removed from
    /// lines that result from wrapping. When `false`, all whitespace is preserved.
    pub trim: bool,

    /// Whether to use hard wrapping mode.
    ///
    /// When `false` (default, soft wrapping), words longer than the column limit
    /// are moved to the next line intact. When `true` (hard wrapping), long words
    /// are broken at the column boundary.
    pub hard: bool,

    /// Whether to respect word boundaries when wrapping.
    ///
    /// When `true` (default), text is wrapped at word boundaries (spaces).
    /// When `false`, text can be wrapped at any character position.
    pub word_wrap: bool,
}

impl Default for WrapOptions {
    fn default() -> Self {
        Self {
            trim: true,
            hard: false,
            word_wrap: true,
        }
    }
}

/// Builder for creating `WrapOptions` with a fluent interface
#[derive(Default)]
pub struct WrapOptionsBuilder {
    options: WrapOptions,
}

impl WrapOptionsBuilder {
    /// Enable or disable hard wrapping
    #[must_use]
    pub const fn hard_wrap(mut self, enabled: bool) -> Self {
        self.options.hard = enabled;
        self
    }

    /// Enable or disable whitespace trimming
    #[must_use]
    pub const fn trim_whitespace(mut self, enabled: bool) -> Self {
        self.options.trim = enabled;
        self
    }

    /// Enable or disable word wrapping
    #[must_use]
    pub const fn word_wrap(mut self, enabled: bool) -> Self {
        self.options.word_wrap = enabled;
        self
    }

    /// Build the final `WrapOptions`
    #[must_use]
    pub const fn build(self) -> WrapOptions {
        self.options
    }
}

impl WrapOptions {
    /// Create a new builder for `WrapOptions`
    #[must_use]
    pub fn builder() -> WrapOptionsBuilder {
        WrapOptionsBuilder::default()
    }
}

/// Check if character is an ANSI escape character
const fn is_escape_char(ch: char) -> bool {
    ch == ansi_codes::ESCAPE_ESC || ch == ansi_codes::ESCAPE_CSI
}

/// Wrap ANSI code with escape sequence
///
/// Creates a complete ANSI escape sequence for the given SGR (Select Graphic Rendition) code.
fn wrap_ansi_code(code: u8) -> String {
    format!(
        "{}{}{}{}",
        ansi_codes::ESCAPE_ESC,
        ansi_codes::ANSI_CSI,
        code,
        ansi_codes::ANSI_SGR_TERMINATOR
    )
}

/// Wrap ANSI hyperlink with escape sequence
///
/// Creates an OSC 8 hyperlink escape sequence for the given URL.
fn wrap_ansi_hyperlink(url: &str) -> String {
    format!(
        "{}{}{}{}",
        ansi_codes::ESCAPE_ESC,
        ansi_codes::ANSI_ESCAPE_LINK,
        url,
        ansi_codes::ANSI_ESCAPE_BELL
    )
}

/// Calculate the visual width of each word in the input string.
///
/// Words are split on whitespace, and their visual width is calculated
/// taking into account ANSI escape sequences and Unicode characters.
fn calculate_word_visual_widths(text: &str) -> Vec<usize> {
    text.split(' ').map(string_width).collect()
}

/// Maximum input size to prevent potential `DoS` attacks
const MAX_INPUT_SIZE: usize = 10_000_000; // 10MB

/// Wrap text with ANSI escape sequence support (with error handling).
///
/// This function provides error handling for edge cases and validates input parameters.
///
/// # Errors
///
/// Returns `WrapError` if:
/// - `columns` is 0
/// - Input string exceeds maximum size limit
pub fn wrap_ansi_checked(
    string: &str,
    columns: usize,
    options: Option<WrapOptions>,
) -> Result<String, WrapError> {
    if columns == 0 {
        return Err(WrapError::InvalidColumnWidth(columns));
    }

    if string.len() > MAX_INPUT_SIZE {
        return Err(WrapError::InputTooLarge(string.len(), MAX_INPUT_SIZE));
    }

    Ok(wrap_ansi(string, columns, options))
}

/// Wrap a long word across multiple rows with ANSI-aware processing
///
/// This function handles wrapping of individual words that exceed the column limit,
/// taking into account ANSI escape sequences that don't contribute to visual width.
fn wrap_word_with_ansi_awareness(rows: &mut Vec<String>, word: &str, columns: usize) {
    if word.is_empty() {
        return;
    }

    // Pre-allocate capacity to reduce reallocations
    let estimated_lines = (string_width(word) / columns.max(1)) + 1;
    if rows.capacity() < rows.len() + estimated_lines {
        rows.reserve(estimated_lines);
    }

    let mut current_line = rows.last().cloned().unwrap_or_default();
    let mut visible_width = string_width(&strip_ansi(&current_line));
    let chars = word.chars();
    let mut ansi_parser = AnsiParser::new();

    for ch in chars {
        let char_width = if ansi_parser.is_in_sequence() {
            ansi_parser.process_char(ch);
            0 // ANSI characters don't contribute to visible width
        } else {
            ansi_parser.process_char(ch);
            if ansi_parser.is_in_sequence() {
                0 // Just entered an ANSI sequence
            } else {
                string_width(&ch.to_string())
            }
        };

        if visible_width + char_width > columns && visible_width > 0 {
            // Start new line
            if let Some(last_row) = rows.last_mut() {
                *last_row = current_line;
            }
            rows.push(String::new());
            current_line = String::new();
            visible_width = 0;
        }

        current_line.push(ch);
        visible_width += char_width;
    }

    // Update the last row
    if let Some(last_row) = rows.last_mut() {
        *last_row = current_line;
    } else {
        rows.push(current_line);
    }
}

/// Remove trailing spaces while preserving ANSI escape sequences.
///
/// This function is ANSI-aware, meaning it won't trim spaces that are
/// part of ANSI escape sequences or that come after invisible sequences.
fn trim_trailing_spaces_ansi_aware(text: &str) -> String {
    let words: Vec<&str> = text.split(' ').collect();
    let mut last_visible = words.len();

    // Find the last word with visible content
    while last_visible > 0 {
        if string_width(words[last_visible - 1]) > 0 {
            break;
        }
        last_visible -= 1;
    }

    if last_visible == words.len() {
        return text.to_string();
    }

    // Reconstruct string: visible words joined with spaces + invisible words concatenated
    let mut result = words[..last_visible].join(" ");
    result.push_str(&words[last_visible..].join(""));
    result
}

/// Core text wrapping implementation that handles both text layout and ANSI sequence preservation.
///
/// This function processes a single line of text and wraps it according to the specified
/// options while maintaining ANSI escape sequences across line boundaries.
fn wrap_text_preserving_ansi_sequences(
    text: &str,
    max_columns: usize,
    wrap_options: WrapOptions,
) -> String {
    if wrap_options.trim && text.trim().is_empty() {
        return String::new();
    }

    let word_widths = calculate_word_visual_widths(text);
    let mut rows = vec![String::new()];

    // Process each word
    for (word_index, word) in text.split(' ').enumerate() {
        process_word_for_wrapping(
            &mut rows,
            word,
            word_index,
            &word_widths,
            max_columns,
            wrap_options,
        );
    }

    // Apply trimming if requested
    if wrap_options.trim {
        rows = rows
            .into_iter()
            .map(|row| trim_trailing_spaces_ansi_aware(&row))
            .collect();
    }

    let wrapped_text = rows.join("\n");
    apply_ansi_preservation_across_lines(&wrapped_text)
}

/// Process a single word for wrapping, handling spacing and line breaks
fn process_word_for_wrapping(
    rows: &mut Vec<String>,
    word: &str,
    word_index: usize,
    word_widths: &[usize],
    max_columns: usize,
    options: WrapOptions,
) {
    // Handle trimming for the current row
    if options.trim {
        if let Some(last_row) = rows.last_mut() {
            *last_row = last_row.trim_start().to_string();
        }
    }

    let mut current_row_width = string_width(rows.last().unwrap_or(&String::new()));

    // Add space between words (except for the first word)
    if word_index != 0 {
        if current_row_width >= max_columns && (!options.word_wrap || !options.trim) {
            rows.push(String::new());
            current_row_width = 0;
        }

        if current_row_width > 0 || !options.trim {
            if let Some(last_row) = rows.last_mut() {
                last_row.push(' ');
                current_row_width += 1;
            }
        }
    }

    let word_width = word_widths[word_index];

    // Handle hard wrapping for long words
    if options.hard && word_width > max_columns {
        let remaining_columns = max_columns - current_row_width;
        let breaks_starting_this_line = 1 + (word_width - remaining_columns - 1) / max_columns;
        let breaks_starting_next_line = (word_width - 1) / max_columns;

        if breaks_starting_next_line < breaks_starting_this_line {
            rows.push(String::new());
        }

        wrap_word_with_ansi_awareness(rows, word, max_columns);
        return;
    }

    // Check if word fits on current line
    if current_row_width + word_width > max_columns && current_row_width > 0 && word_width > 0 {
        if !options.word_wrap && current_row_width < max_columns {
            wrap_word_with_ansi_awareness(rows, word, max_columns);
            return;
        }
        rows.push(String::new());
    }

    // Handle character-level wrapping
    if current_row_width + word_width > max_columns && !options.word_wrap {
        wrap_word_with_ansi_awareness(rows, word, max_columns);
        return;
    }

    // Add word to current row
    if let Some(last_row) = rows.last_mut() {
        last_row.push_str(word);
    }
}

// Pre-compiled regex patterns for better performance
static CSI_REGEX: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r"^\u{001B}\[(\d+)m").unwrap());
static OSC_REGEX: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r"^\u{001B}\]8;;([^\u{0007}]*)\u{0007}").unwrap());

/// Apply ANSI sequence preservation across line boundaries
///
/// This function processes the wrapped text and ensures that ANSI escape sequences
/// are properly closed before newlines and reopened after newlines.
fn apply_ansi_preservation_across_lines(text: &str) -> String {
    let mut result = String::with_capacity(text.len() * 2); // Pre-allocate for efficiency
    let mut ansi_state = AnsiState::default();
    let chars: Vec<char> = text.chars().collect();
    let mut char_index = 0;

    for (index, &character) in chars.iter().enumerate() {
        result.push(character);

        if is_escape_char(character) {
            let remaining = &text[char_index..];

            // Try to match CSI sequence (e.g., \u001B[31m)
            if let Some(caps) = CSI_REGEX.captures(remaining) {
                if let Some(code_match) = caps.get(1) {
                    if let Ok(code) = code_match.as_str().parse::<u8>() {
                        ansi_state.update_with_code(code);
                    }
                }
            }
            // Try to match OSC hyperlink sequence
            else if let Some(caps) = OSC_REGEX.captures(remaining) {
                if let Some(uri_match) = caps.get(1) {
                    ansi_state.update_with_hyperlink(uri_match.as_str());
                }
            }
        }

        // Handle newlines: close styles before, reopen after
        if index + 1 < chars.len() && chars[index + 1] == '\n' {
            result.push_str(&ansi_state.apply_before_newline());
        } else if character == '\n' {
            result.push_str(&ansi_state.apply_after_newline());
        }

        char_index += character.len_utf8();
    }

    result
}

/// Wrap text with ANSI escape sequence support.
///
/// This is the main function that wraps text while preserving ANSI escape sequences
/// for colors, styles, and hyperlinks. It handles Unicode characters correctly and
/// provides flexible wrapping options.
///
/// # Arguments
///
/// * `string` - The input text to wrap (may contain ANSI escape sequences)
/// * `columns` - The maximum width in columns for each line
/// * `options` - Optional configuration for wrapping behavior
///
/// # Returns
///
/// A string with the text wrapped to the specified width, with ANSI sequences preserved
///
/// # Examples
///
/// ## Basic text wrapping
/// ```rust
/// use wrap_ansi::wrap_ansi;
///
/// let text = "The quick brown fox jumps over the lazy dog";
/// let wrapped = wrap_ansi(text, 20, None);
/// println!("{}", wrapped);
/// // Output:
/// // The quick brown fox
/// // jumps over the lazy
/// // dog
/// ```
///
/// ## Wrapping colored text
/// ```rust
/// use wrap_ansi::wrap_ansi;
///
/// // Red text that will be wrapped while preserving color
/// let colored = "\u{001B}[31mThis is a long red text that will be wrapped\u{001B}[39m";
/// let wrapped = wrap_ansi(colored, 15, None);
/// // Each line will have proper color codes: open at start, close at end
/// ```
///
/// ## Custom wrapping options
/// ```rust
/// use wrap_ansi::{wrap_ansi, WrapOptions};
///
/// let text = "word1 verylongwordthatexceedslimit word3";
/// let options = WrapOptions {
///     hard: true,        // Break long words
///     trim: false,       // Keep whitespace
///     word_wrap: true,   // Respect word boundaries
/// };
/// let wrapped = wrap_ansi(text, 10, Some(options));
/// ```
///
/// # ANSI Support
///
/// The function correctly handles:
/// - **Colors**: Foreground (30-37, 90-97) and background (40-47, 100-107)
/// - **Resets**: Color resets (39, 49) and general reset (0)
/// - **Hyperlinks**: OSC 8 sequences for clickable links
/// - **Other SGR codes**: Bold, italic, underline, etc.
///
/// When text with ANSI codes is wrapped across multiple lines, each line gets
/// complete escape sequences (opening codes at the start, closing codes at the end).
///
/// # Unicode Support
///
/// - **Fullwidth characters** (like CJK characters) are counted as 2 columns
/// - **Surrogate pairs** are handled correctly
/// - **Combining characters** don't add to the width
///
/// # Performance
///
/// The function uses pre-compiled regex patterns and efficient string operations
/// for good performance even with complex ANSI sequences.
#[must_use]
pub fn wrap_ansi(string: &str, columns: usize, options: Option<WrapOptions>) -> String {
    let opts = options.unwrap_or_default();

    string
        .replace("\r\n", "\n")
        .split('\n')
        .map(|line| wrap_text_preserving_ansi_sequences(line, columns, opts))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests;
