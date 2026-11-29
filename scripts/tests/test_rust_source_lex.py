#!/usr/bin/env python3
"""Unit tests for scripts/tests/rust_source_lex.py raw-string and linear-time behavior."""

from __future__ import annotations

from pathlib import Path
import sys
import time
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
import rust_source_lex as lex  # noqa: E402


class RustSourceLexTests(unittest.TestCase):
    def test_raw_strings_masked_at_nonzero_offsets(self) -> None:
        source = (
            'fn alpha() {\n'
            '    let a = r"hello { world }";\n'
            '    let b = r#"inner "quote" { brace }"#;\n'
            '    let c = br##"bytes "# still inside { }"##;\n'
            '    let d = cr#"cstr { }"#;\n'
            '    let identifier_r = "not_raw";\n'
            '}\n'
        )
        masked = lex.rust_mask(source, literals=True)
        self.assertEqual(len(masked), len(source))
        self.assertEqual(masked.count("\n"), source.count("\n"))
        self.assertNotIn("hello", masked)
        self.assertNotIn("still inside", masked)
        self.assertNotIn("not_raw", masked)
        self.assertIn("identifier_r", masked)
        # Brace depth inside the body must ignore braces inside raw strings.
        closing_idx = source.rindex("}")
        self.assertEqual(lex.brace_depth(source, closing_idx), 1)

    def test_raw_string_unterminated_fails_closed(self) -> None:
        with self.assertRaises(ValueError):
            lex.rust_mask('let x = r#"unterminated;', literals=True)

    def test_nested_block_comments_preserve_length_and_newlines(self) -> None:
        source = "/* outer /* inner\n still comment */ outer */\nfn ok() {}\n"
        masked = lex.rust_mask(source, literals=True)
        self.assertEqual(len(masked), len(source))
        self.assertEqual(masked.count("\n"), source.count("\n"))
        self.assertIn("fn ok() {}", masked)

    def test_linear_time_on_large_rust_source(self) -> None:
        # 250 KiB realistic Rust body with identifiers, comments, and raw strings.
        chunk = (
            "pub fn sample_handler(x: usize) -> &'static str {\n"
            '    // line comment with r#"fake raw"#\n'
            '    let _s = r#"raw_payload_value"#;\n'
            "    if x > 0 { \"ok\" } else { \"zero\" }\n"
            "}\n"
        )
        source = chunk * 1600  # ~260 KiB
        lex.rust_mask.cache_clear()
        start = time.monotonic()
        masked = lex.rust_mask(source, literals=True)
        elapsed = time.monotonic() - start
        self.assertEqual(len(masked), len(source))
        self.assertNotIn("raw_payload_value", masked)
        # O(N^2) slicing takes multiple seconds; O(N) completes well under 0.5s.
        self.assertLess(
            elapsed,
            0.5,
            f"rust_mask took {elapsed:.3f}s on {len(source)} bytes (expected < 0.5s)",
        )


if __name__ == "__main__":
    unittest.main()
