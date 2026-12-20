from ..registry import Language, converter
from .base import Converter, G2PGroup, G2PWord, G2PReading
from .text import split_words, word_spans


@converter(id="passthrough", language=Language.ANY)
class PassthroughConverter(Converter):
    """Catch-all converter that returns each token as its own phoneme.
    Typically placed last in a chain as a fallback for unconverted tokens."""

    def find(self, text: str) -> tuple[int, int] | None:
        return next(word_spans(text), None)

    def convert(self, text: str) -> list[G2PWord]:
        return [G2PWord(text=t, readings=[G2PReading(paths=[
            [G2PGroup(script=t, phonemes=[t])],
        ])]) for t in split_words(text)]

