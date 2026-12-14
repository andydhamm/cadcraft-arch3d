"""Licence handling for the library package tool.

This is the single table of which licences are allowed to be shipped inside an
installable package and where the text of each licence lives. :mod:`package` uses
:func:`family` to split a catalog into packages and :func:`text_url` to write the
licence link into ``LICENCES.md`` and ``ATTRIBUTION-rows.md``.
"""

__all__ = ["REDISTRIBUTABLE", "REPOSITORY", "family", "text_url"]

#: Licences we are allowed to ship inside a package.
REDISTRIBUTABLE = {
    "CC0-1.0",
    "CC-BY-3.0",
    "CC-BY-3.0-US",
    "CC-BY-4.0",
    "LAL-1.3",
    "MIT",
    "Apache-2.0",
    "MIT OR Apache-2.0",
}

#: Licences whose items go into the repository: everything redistributable except
#: the Legal Artistic License, which is installed as its own package.
REPOSITORY = REDISTRIBUTABLE - {"LAL-1.3"}

#: The URL of the text of each licence.
_TEXT_URLS = {
    "CC0-1.0": "https://creativecommons.org/publicdomain/zero/1.0/",
    "CC-BY-3.0": "https://creativecommons.org/licenses/by/3.0/",
    "CC-BY-3.0-US": "https://creativecommons.org/licenses/by/3.0/us/",
    "CC-BY-4.0": "https://creativecommons.org/licenses/by/4.0/",
    "LAL-1.3": "https://www.lal.cc",
    "MIT": "https://opensource.org/licenses/MIT",
    "Apache-2.0": "https://www.apache.org/licenses/LICENSE-2.0",
    "MIT OR Apache-2.0": "https://opensource.org/licenses/MIT",
}


def family(licence):
    """Return the family of ``licence``: ``'cc'``, ``'lal'`` or ``'own'``.

    CC0 and CC-BY licences are the ``cc`` family, ``LAL-1.3`` is the ``lal``
    family and the open-source licences (MIT, Apache-2.0, ``MIT OR Apache-2.0``)
    are the ``own`` family. Returns ``None`` for any licence that is not in
    :data:`REDISTRIBUTABLE`.
    """
    if licence not in REDISTRIBUTABLE:
        return None
    if licence.startswith("CC"):
        return "cc"
    if licence == "LAL-1.3":
        return "lal"
    return "own"


def text_url(licence):
    """Return the URL of the licence text, or ``None`` if the licence is unknown."""
    return _TEXT_URLS.get(licence)
