"""Tests for the pages for saving a login of e2e/fixture-site/server.py, over
http and HTTPS.

They read the pages as a browser gets them and send what their forms would
send. That a script moves the focus on /signup-steal needs a browser:
scripts/e2e-mac.sh has the cases for these pages. Every value is invented, and
nothing leaves this machine.
"""

import html.parser
import http.client
import json
import pathlib
import sys
import unittest
import urllib.parse

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))

# As a module, so that its tests aren't collected here a second time.
import test_https_site as https_site  # noqa: E402

NEW = " #wfsecret-new \"ü' "
VALUES = {"username": "wf-new-user", "password": NEW, "current": "wfsecret-old", "new": NEW, "repeat": NEW,
          "search": ""}

SIGNUP = [("username", "Username", "text", "username"),
          ("password", "Password", "password", "new-password"),
          ("repeat", "Repeat password", "password", "new-password")]

# Page: name, label, type and autocomplete value of each field, and the name
# of the one with the focus.
FORMS = {
    "/signup": (SIGNUP, "username"),
    "/change-password": ([("current", "Current password", "password", "current-password"),
                          ("new", "New password", "password", "new-password"),
                          ("repeat", "Repeat password", "password", "new-password")], "current"),
    "/signup-frame": (SIGNUP, "username"),
    "/signup-steal": (SIGNUP + [("search", "Search", "text", "off")], "password"),
}


class Page(html.parser.HTMLParser):
    """The fields, labels, frames, form targets and scripts of a page."""

    def __init__(self, text):
        super().__init__()
        self.fields, self.labels, self.frames, self.actions = {}, {}, [], []
        self.script, self.tag, self.label = "", None, None
        self.feed(text)

    def handle_starttag(self, tag, attrs):
        attrs = dict(attrs)
        self.tag = tag
        if tag == "input":
            self.fields[attrs["name"]] = attrs
        elif tag == "label":
            self.label = attrs["for"]
        elif tag == "iframe":
            self.frames.append(attrs["src"])
        elif tag == "form":
            self.actions.append((attrs["method"], attrs["action"]))

    def handle_endtag(self, tag):
        self.tag = None

    def handle_data(self, data):
        if self.tag == "label":
            self.labels[self.label] = data
        elif self.tag == "script":
            self.script += data

    def described(self):
        """The fields as in FORMS."""
        return [(name, self.labels.get(f["id"]), f["type"], f["autocomplete"]) for name, f in self.fields.items()]

    def focused(self):
        return [name for name, f in self.fields.items() if "autofocus" in f]


class SavePages:
    """The tests, for both ways to serve the site."""

    def get(self, url):
        status, body = self.request(url)
        self.assertEqual(status, 200, url)
        return Page(body)

    def send_form(self, url, page):
        """Sends the page's form as a browser would. Returns what the record must have."""
        [(method, action)] = page.actions
        self.assertEqual(method, "post")
        values = {name: VALUES[name] for name in page.fields}
        self.assertEqual(self.request(urllib.parse.urljoin(url, action), values)[0], 200)
        split = urllib.parse.urlsplit(url)
        return split.path[1:], split.scheme, split.hostname, values

    def assert_record(self, expected):
        record = json.loads(self.request(self.page_url + "/submissions")[1])
        self.assertEqual([(e["case"], e["scheme"], e["host"], e["values"]) for e in record], expected)

    def test_fields_and_focus(self):
        for path, (fields, first) in FORMS.items():
            with self.subTest(path):
                page = self.get(self.page_url + path)
                self.assertEqual(page.described(), fields)
                self.assertEqual(page.focused(), [first])

    def test_focus_can_be_chosen(self):
        for path, (fields, first) in FORMS.items():
            for name, *_ in fields:
                with self.subTest(path, focus=name):
                    self.assertEqual(self.get(f"{self.page_url}{path}?focus={name}").focused(), [name])
            with self.subTest(path, focus="unknown"):
                self.assertEqual(self.get(self.page_url + path + "?focus=%3Cb%3E").focused(), [first])

    def test_every_field_comes_back_from_the_record(self):
        for path in FORMS:
            with self.subTest(path):
                self.assertEqual(self.request(self.page_url + "/reset", {})[0], 200)
                url = self.page_url + path
                self.assert_record([self.send_form(url, self.get(url))])

    def test_the_cross_page_has_the_form_of_another_host(self):
        self.assertEqual(self.request(self.page_url + "/reset", {})[0], 200)
        page = self.get(self.page_url + "/signup-cross")
        self.assertEqual((page.fields, page.actions), ({}, []))
        self.assertEqual(page.frames, [self.frame_url + "/signup-frame"])
        self.assertNotEqual(urllib.parse.urlsplit(self.frame_url).hostname,
                            urllib.parse.urlsplit(self.page_url).hostname)
        [url] = page.frames
        frame = self.get(url)
        self.assertEqual(frame.described(), SIGNUP)
        self.assert_record([self.send_form(url, frame)])

    def test_only_the_steal_page_has_a_script(self):
        for path in [*FORMS, "/signup-cross"]:
            with self.subTest(path):
                script = self.get(self.page_url + path).script
                if path == "/signup-steal":
                    self.assertIn("p.value.length >= 3", script)
                    self.assertIn("s.focus()", script)
                else:
                    self.assertEqual(script, "")


class OverHttps(SavePages, https_site.SharedSite):
    def setUp(self):
        super().setUp()
        self.page_url, self.frame_url = self.site.info["login"], self.site.info["frame"]

    def request(self, url, data=None):
        split = urllib.parse.urlsplit(url)
        self.assertEqual((split.scheme, split.port), ("https", self.site.port), url)
        target = split.path + ("?" + split.query if split.query else "")
        status, _, body = self.site.request(target, host=split.hostname, data=data)
        return status, body


class OverHttp(SavePages, https_site.SiteTest):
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
