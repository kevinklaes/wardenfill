"""Tests for the payment pages of e2e/fixture-site/server.py, over http and HTTPS.

They read the pages as a browser gets them and send what the pages' script
would send. The script itself needs a browser: scripts/e2e-mac.sh has the cases
that run it. Every value is invented, and nothing leaves this machine.
"""

import html.parser
import http.client
import json
import pathlib
import re
import sys
import unittest
import urllib.parse

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

# As a module, so that its tests aren't collected here a second time.
import test_https_site as https_site  # noqa: E402

CARD = {"number": "9999123456789012", "name": "wfcard-Alice Everyday", "expiry": "03/29", "month": "03",
        "year": "2029", "month-list": "03", "year-list": "2029", "code": "917", "zip": "00501", "zip-2": "99950",
        "otp": "123456", "email": "alice@example.com"}

# Page: the fields on it, and those of each of its frames.
PAGES = {
    "/pay": (["number", "name", "expiry", "code", "zip"], []),
    "/pay-split": (["number", "name", "month", "year", "code", "zip"], []),
    "/pay-select": (["number", "month-list", "year-list", "code"], []),
    "/pay-frames": (["name", "zip"], [["number"], ["expiry"], ["code"]]),
    "/pay-one-frame": ([], [["number", "name", "expiry", "code", "zip"]]),
    "/pay-format": (["number", "expiry", "code"], []),
    "/pay-auto": (["name", "number", "expiry", "code", "zip"], []),
    "/pay-auto-frames": ([], [["name"], ["number"], ["expiry"], ["code"], ["zip"]]),
    "/pay-shipping": (["number", "name", "expiry", "code", "zip-2"], []),
    "/pay-otp": (["number", "expiry", "otp", "code"], []),
    "/pay-email": (["number", "expiry", "email", "code"], []),
}


class Page(html.parser.HTMLParser):
    """The fields, frames, form target and script of a page."""

    def __init__(self, text):
        super().__init__()
        self.fields, self.frames, self.actions, self.labels = {}, [], [], {}
        self.script, self.addresses, self.groups = "", [], {}
        self.tag, self.label, self.group = None, None, None
        self.feed(text)

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        self.tag = tag
        self.addresses += [attrs[k] for k in ("href", "src", "action") if k in attrs]
        if tag in ("input", "select"):
            self.fields[attrs["name"]] = dict(attrs, tag=tag)
            self.groups[attrs["name"]] = self.group
        elif tag == "iframe":
            self.frames.append(attrs["src"])
        elif tag == "form":
            self.actions.append(attrs["action"])
        elif tag == "label":
            self.label = attrs["for"]
        elif attrs.get("role") == "group":
            self.group = attrs["aria-label"]

    def handle_endtag(self, tag):
        self.tag = None
        if tag == "div":
            self.group = None

    def handle_data(self, data):
        if self.tag == "label":
            self.labels[self.label] = data
        elif self.tag == "script":
            self.script += data


class PaymentPages:
    """The tests, for both ways to serve the site."""

    def get(self, url):
        status, body = self.request(url)
        self.assertEqual(status, 200, url)
        return Page(body)

    def frames(self, page):
        """The address and the content of each frame."""
        return [(url, self.get(url)) for url in page.frames]

    def record(self):
        return json.loads(self.request(self.page_url + "/submissions")[1])

    def everything(self):
        """Address and page of every payment page and of every frame in one."""
        for path in PAGES:
            page = self.get(self.page_url + path)
            yield self.page_url + path, page
            yield from self.frames(page)

    def test_each_page_has_its_fields_and_frames(self):
        for path, (fields, frames) in PAGES.items():
            with self.subTest(path):
                page = self.get(self.page_url + path)
                self.assertEqual(list(page.fields), fields)
                self.assertEqual([list(frame.fields) for _, frame in self.frames(page)], frames)

    def test_this_list_and_the_index_have_every_page(self):
        index = self.get(self.page_url + "/").addresses
        frames = {urllib.parse.urlsplit(url).path for path in PAGES
                  for url in self.get(self.page_url + path).frames}
        self.assertEqual({p for p in index if p.startswith("/pay")}, set(PAGES) | frames)

    def test_no_address_outside_the_site(self):
        for url, page in self.everything():
            with self.subTest(url):
                for address in page.addresses:
                    full = urllib.parse.urljoin(url, address)
                    self.assertIn("{0.scheme}://{0.netloc}".format(urllib.parse.urlsplit(full)),
                                  (self.page_url, self.frame_url), address)
                # The script has none at all: it sends to its form's target.
                self.assertTrue(page.script)
                self.assertNotIn("//", re.sub(r"(?m)^\s*//.*$", "", page.script))
                self.assertEqual(re.findall(r"fetch\((.*?), ", page.script), ['form.getAttribute("action")'])

    def test_frames_are_on_another_host(self):
        page_host = urllib.parse.urlsplit(self.page_url).hostname
        for path, (_, frames) in PAGES.items():
            for url in self.get(self.page_url + path).frames:
                with self.subTest(url):
                    self.assertTrue(url.startswith(self.frame_url + path + "/"))
                    self.assertNotEqual(urllib.parse.urlsplit(url).hostname, page_host)

    def test_every_field_comes_back_from_the_record(self):
        for path in PAGES:
            with self.subTest(path):
                self.assertEqual(self.request(self.page_url + "/reset", {})[0], 200)
                page = self.get(self.page_url + path)
                expected = []
                for url, part in [(self.page_url + path, page), *self.frames(page)]:
                    self.assertEqual(part.actions, ["/submit" + path])
                    values = dict({name: CARD[name] for name in part.fields}, tabs="1", returns="0")
                    self.assertEqual(self.request(urllib.parse.urljoin(url, part.actions[0]), values)[0], 200)
                    split = urllib.parse.urlsplit(url)
                    expected.append((path[1:], split.scheme, split.hostname, values))
                self.assertEqual([(e["case"], e["scheme"], e["host"], e["values"]) for e in self.record()], expected)

    def test_an_empty_field_is_in_the_record(self):
        self.request(self.page_url + "/reset", {})
        self.request(self.page_url + "/submit/pay", {"number": CARD["number"], "code": ""})
        self.assertEqual([e["values"] for e in self.record()], [{"number": CARD["number"], "code": ""}])

    def test_focus(self):
        def focused(path):
            """The field with the focus, on the page or in a frame."""
            page = self.get(self.page_url + path)
            return [name for part in [page, *(frame for _, frame in self.frames(page))]
                    for name, attrs in part.fields.items() if "autofocus" in attrs]

        for path, first in (("/pay", "number"), ("/pay-frames", "name"), ("/pay-one-frame", "number"),
                            ("/pay-auto-frames", "name")):
            with self.subTest(path):
                self.assertEqual(focused(path), [first])
                self.assertEqual(focused(path + "?focus=code"), ["code"])
                self.assertEqual(focused(path + "?focus=%3Cb%3E"), [first])

    def test_every_field_has_a_label_of_its_own(self):
        for url, page in self.everything():
            with self.subTest(url):
                self.assertEqual(set(page.labels), {f["id"] for f in page.fields.values()})
                self.assertTrue(all(page.labels.values()))

    def test_what_makes_a_page_special(self):
        def fields(path):
            return self.get(self.page_url + path).fields

        self.assertEqual(fields("/pay")["expiry"]["placeholder"], "MM / YY")
        self.assertEqual(fields("/pay-split")["year"]["placeholder"], "YYYY")
        lists = fields("/pay-select")
        self.assertEqual([n for n, f in lists.items() if f["tag"] == "select"], ["month-list", "year-list"])
        self.assertIn("data-format", fields("/pay-format")["number"])
        self.assertEqual(fields("/pay-otp")["otp"]["autocomplete"], "one-time-code")
        self.assertEqual(fields("/pay-email")["email"]["type"], "email")

        shipping = self.get(self.page_url + "/pay-shipping")
        self.assertEqual({n: g for n, g in shipping.groups.items() if g}, {"zip-2": "Shipping address"})

        # On these, a field that has all of its value moves the focus on. A
        # name has no such length.
        page = self.get(self.page_url + "/pay-auto-frames")
        for parts in ([self.get(self.page_url + "/pay-auto")], [frame for _, frame in self.frames(page)]):
            full = {n: f.get("data-full") for part in parts for n, f in part.fields.items()}
            self.assertEqual(full, {n: None if n == "name" else str(len(CARD[n])) for n in full})


class OverHttps(PaymentPages, https_site.SharedSite):
    def setUp(self):
        super().setUp()
        self.page_url, self.frame_url = self.site.info["login"], self.site.info["frame"]

    def request(self, url, data=None):
        split = urllib.parse.urlsplit(url)
        self.assertEqual((split.scheme, split.port), ("https", self.site.port), url)
        target = split.path + ("?" + split.query if split.query else "")
        status, _, body = self.site.request(target, host=split.hostname, data=data)
        return status, body


class OverHttp(PaymentPages, https_site.SiteTest):
    @classmethod
    def setUpClass(cls):
        cls.port = https_site.free_port()
        cls.site = https_site.Site(https=False, port=cls.port)
        cls.addClassCleanup(cls.site.discard)
        https_site.wait_for("the http site", lambda: "fixture site on" in cls.site.output())
        cls.page_url, cls.frame_url = f"http://localhost:{cls.port}", f"http://127.0.0.1:{cls.port}"

    def request(self, url, data=None):
        split = urllib.parse.urlsplit(url)
        self.assertEqual((split.scheme, split.port), ("http", self.port), url)
        c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        try:
            body = None if data is None else urllib.parse.urlencode(data)
            target = split.path + ("?" + split.query if split.query else "")
            c.request("GET" if data is None else "POST", target, body, {"Host": split.netloc})
            answer = c.getresponse()
            return answer.status, answer.read().decode()
        finally:
            c.close()


if __name__ == "__main__":
    unittest.main()
