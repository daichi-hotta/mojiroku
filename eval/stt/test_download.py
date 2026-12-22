import contextlib
import hashlib
import http.client
import io
from pathlib import Path
import ssl
import tempfile
import unittest
import urllib.error

from download import download

URL = "https://example.invalid/test.tsv"
BODY = b"recordings\n"
DIGEST = hashlib.sha256(BODY).hexdigest()


def http_error(code: int, retry_after: str | None = None) -> urllib.error.HTTPError:
    headers = http.client.HTTPMessage()
    if retry_after is not None:
        headers["Retry-After"] = retry_after
    return urllib.error.HTTPError(URL, code, "error", headers, None)


class DroppedStream(io.BytesIO):
    def read(self, *args):
        raise http.client.IncompleteRead(b"partial")


class TlsFailedStream(io.BytesIO):
    def read(self, *args):
        raise ssl.SSLError("DECRYPTION_FAILED_OR_BAD_RECORD_MAC")


class ClosedEarlyStream(io.BytesIO):
    """Ends cleanly before its Content-Length, as HTTPResponse does on an early FIN."""

    def __init__(self):
        super().__init__(BODY[:3])
        self.headers = http.client.HTTPMessage()
        self.headers["Content-Length"] = str(len(BODY))


class FakeOpener:
    """Raises (or returns) each outcome in turn; anything else is the body."""

    def __init__(self, *outcomes):
        self.outcomes = list(outcomes)
        self.calls = 0

    def __call__(self, url, timeout):
        self.calls += 1
        outcome = self.outcomes.pop(0)
        if isinstance(outcome, BaseException):
            raise outcome
        return outcome


class DownloadRetryTests(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.path = Path(self.dir.name) / "test.tsv"
        self.waits = []

    def tearDown(self):
        self.dir.cleanup()

    def run_download(self, opener, expected=DIGEST):
        with contextlib.redirect_stdout(io.StringIO()) as out:
            download(URL, self.path, expected, opener=opener, sleep=self.waits.append)
        return out.getvalue()

    def test_succeeds_after_a_429(self):
        opener = FakeOpener(http_error(429), io.BytesIO(BODY))
        out = self.run_download(opener)
        self.assertEqual(self.path.read_bytes(), BODY)
        self.assertEqual(self.waits, [5])
        self.assertIn("Retrying", out)

    def test_waits_for_retry_after_seconds_capped_at_sixty(self):
        opener = FakeOpener(http_error(503, "7"), http_error(429, "600"),
                            http_error(429, "Wed, 21 Oct 2026 07:28:00 GMT"),
                            io.BytesIO(BODY))
        self.run_download(opener)
        self.assertEqual(self.waits, [7, 60, 20])

    def test_gives_up_after_five_tries(self):
        opener = FakeOpener(*(http_error(502) for _ in range(5)))
        with self.assertRaises(urllib.error.HTTPError) as caught:
            self.run_download(opener)
        caught.exception.close()
        self.assertEqual(opener.calls, 5)
        self.assertEqual(self.waits, [5, 10, 20, 40])
        self.assertFalse(self.path.exists())

    def test_does_not_retry_a_404(self):
        opener = FakeOpener(http_error(404), io.BytesIO(BODY))
        with self.assertRaises(urllib.error.HTTPError) as caught:
            self.run_download(opener)
        caught.exception.close()
        self.assertEqual(opener.calls, 1)
        self.assertEqual(self.waits, [])

    def test_restarts_the_partial_file_after_a_dropped_connection(self):
        opener = FakeOpener(DroppedStream(), urllib.error.URLError("reset"),
                            TimeoutError(), io.BytesIO(BODY))
        self.run_download(opener)
        self.assertEqual(self.path.read_bytes(), BODY)
        self.assertEqual(self.waits, [5, 10, 20])

    def test_retries_a_body_shorter_than_its_content_length(self):
        opener = FakeOpener(ClosedEarlyStream(), io.BytesIO(BODY))
        self.run_download(opener)
        self.assertEqual(self.path.read_bytes(), BODY)
        self.assertEqual(self.waits, [5])

    def test_retries_a_tls_error_while_reading_the_body(self):
        opener = FakeOpener(TlsFailedStream(), io.BytesIO(BODY))
        self.run_download(opener)
        self.assertEqual(self.path.read_bytes(), BODY)
        self.assertEqual(self.waits, [5])

    def test_checksum_mismatch_is_not_retried(self):
        opener = FakeOpener(io.BytesIO(b"other\n"), io.BytesIO(BODY))
        with self.assertRaises(ValueError):
            self.run_download(opener)
        self.assertEqual(opener.calls, 1)


if __name__ == "__main__":
    unittest.main()
