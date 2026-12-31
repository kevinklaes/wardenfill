"""Certificates for one run of the HTTPS test site, made with `openssl`.

Works with OpenSSL and with macOS's LibreSSL. The certificate authority (CA)
can sign only for the test domains in site.json, its key is deleted as soon as
the site's certificate is signed, and everything expires after a day.
"""

import contextlib
import json
import os
import pathlib
import secrets
import shutil
import subprocess

SITE = json.loads((pathlib.Path(__file__).resolve().parent / "site.json").read_text())
HOSTS = [SITE["login"], SITE["frame"], SITE["lookalike"]]

# Each certificate has its own config file with its own name in it: LibreSSL
# ignores -subj when the config says `prompt = no`.
CONFIG = """[req]
prompt = no
distinguished_name = name
x509_extensions = extensions
[name]
CN = {name}
[extensions]
subjectKeyIdentifier = hash
authorityKeyIdentifier = keyid:always
{extensions}
"""

CA_EXTENSIONS = """basicConstraints = critical,CA:TRUE,pathlen:0
keyUsage = critical,keyCertSign
nameConstraints = critical,@constraints
[constraints]
{permitted}
excluded;IP.0 = 0.0.0.0/0.0.0.0
excluded;IP.1 = 0:0:0:0:0:0:0:0/0:0:0:0:0:0:0:0"""

SITE_EXTENSIONS = """basicConstraints = critical,CA:FALSE
keyUsage = critical,digitalSignature
extendedKeyUsage = serverAuth
subjectAltName = @hosts
[hosts]
{hosts}"""


class CertError(Exception):
    """The certificates couldn't be made. The message says why."""


@contextlib.contextmanager
def private_files():
    """Files made in here, by openssl too, can be read by their owner only."""
    old = os.umask(0o077)
    try:
        yield
    finally:
        os.umask(old)


def openssl(*args):
    program = shutil.which("openssl")
    if program is None:
        raise CertError("the HTTPS test site needs the `openssl` command, and it isn't on PATH")
    r = subprocess.run([program, *map(str, args)], stdin=subprocess.DEVNULL,
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    if r.returncode != 0:
        output = r.stdout.decode(errors="replace").strip()
        raise CertError(f"`{program} {args[0]}` failed with status {r.returncode}: {output}")


def new_key(path):
    openssl("ecparam", "-name", "prime256v1", "-genkey", "-noout", "-out", path)


def serial():
    return hex(secrets.randbits(126) + 1)


def new_ca(folder):
    """Makes ca.key and ca.crt in `folder`."""
    folder = pathlib.Path(folder)
    config = folder / "ca.cnf"
    permitted = "\n".join(f"permitted;DNS.{i} = {d}" for i, d in enumerate(SITE["domains"]))
    with private_files():
        config.write_text(CONFIG.format(
            name=SITE["ca_name"], extensions=CA_EXTENSIONS.format(permitted=permitted)))
        new_key(folder / "ca.key")
        openssl("req", "-new", "-x509", "-sha256", "-days", "1", "-set_serial", serial(),
                "-config", config, "-key", folder / "ca.key", "-out", folder / "ca.crt")
    config.unlink()


def sign(folder, names):
    """Makes site.key and site.crt for `names`, signed by the CA in `folder`."""
    folder = pathlib.Path(folder)
    config, request = folder / "site.cnf", folder / "site.csr"
    hosts = "\n".join(f"DNS.{i} = {n}" for i, n in enumerate(names))
    with private_files():
        config.write_text(CONFIG.format(
            name="wardenfill test site", extensions=SITE_EXTENSIONS.format(hosts=hosts)))
        new_key(folder / "site.key")
        openssl("req", "-new", "-sha256", "-config", config,
                "-key", folder / "site.key", "-out", request)
        openssl("x509", "-req", "-sha256", "-days", "1", "-set_serial", serial(),
                "-in", request, "-CA", folder / "ca.crt", "-CAkey", folder / "ca.key",
                "-extfile", config, "-extensions", "extensions", "-out", folder / "site.crt")
    config.unlink()
    request.unlink()


def make_site_cert(folder):
    """Leaves ca.crt, site.crt and site.key in `folder`, and no CA key."""
    try:
        new_ca(folder)
        sign(folder, HOSTS)
    finally:
        with contextlib.suppress(FileNotFoundError):
            (pathlib.Path(folder) / "ca.key").unlink()
