"""Donne l'identite "Claude Browser" aux sources de Chromium.

    python apply.py hook <ungoogled-chromium-windows>   # avant la compilation
    python apply.py apply <sources_chromium>            # appele par build.py

Chaque remplacement attendu est verifie : si Chromium change, le script echoue
au debut de la compilation au lieu de produire un navigateur a moitie renomme.
"""
import re
import sys
from pathlib import Path

NAME = 'Claude Browser'
EXE = 'claude-browser.exe'
ICON = Path(__file__).resolve().parent.parent / 'icon' / 'icon.png'
STAMP = 'CLAUDE_BRAND_APPLIED'

GRD_FILES = ('chrome/app/chromium_strings.grd',
             'components/components_chromium_strings.grd')
# Ce message attribue le projet libre Chromium : il doit rester intact.
KEEP_MESSAGES = {'IDS_VERSION_UI_LICENSE'}
NAME_RE = re.compile(r'\bChromium\b(?!\s*(?:OS\b|Authors\b|open source))')
MESSAGE_RE = re.compile(
    r'(<message\b(?:[^>"\']|"[^"]*"|\'[^\']*\')*(?<!/)>)(.*?)(</message>)', re.S)
TRANSLATION_RE = re.compile(r'(<translation id=")(\d+)("[^>]*>)(.*?)(</translation>)', re.S)


def read(path):
    with open(path, encoding='utf-8', newline='') as f:
        return f.read()


def write(path, text):
    with open(path, 'w', encoding='utf-8', newline='') as f:
        f.write(text)


def replace_exact(path, old, new, count=1):
    text = read(path)
    found = text.count(old)
    if found != count:
        raise SystemExit(f'{path}: {old!r} trouve {found} fois, attendu {count}')
    write(path, text.replace(old, new))


def rename_text(fragment):
    """Renomme dans le texte, jamais dans les balises ni les commentaires."""
    parts = re.split(r'(<!--.*?-->|<[^>]*>)', fragment, flags=re.S)
    return ''.join(p if p.startswith('<') else NAME_RE.sub(NAME, p) for p in parts)


def rename_message(match):
    opening = match.group(1)
    name = re.search(r'\bname="([^"]+)"', opening)
    if name and name.group(1) in KEEP_MESSAGES:
        return match.group(0)
    return opening + rename_text(match.group(2)) + match.group(3)


def message_ids(source, grd):
    """Identifiants de traduction calcules par grit, dans l'ordre du fichier."""
    sys.path.insert(0, str(source / 'tools' / 'grit'))
    from grit import grd_reader
    from grit.node import misc
    # La validation evalue les conditions <if>, qui exigent les variables de
    # compilation. On veut au contraire tous les messages, sans les evaluer.
    misc.GritNode.ValidateUniqueIds = lambda self: None
    root = grd_reader.Parse(str(grd), debug=False)
    return [node.GetCliques()[0].GetId()
            for node in root.Preorder() if node.name == 'message']


def rename_strings(source, relative):
    # L'identifiant d'une traduction depend du texte anglais : apres le
    # renommage il faut reporter les nouveaux identifiants dans les .xtb.
    grd = source / relative
    before = message_ids(source, grd)

    text = read(grd)
    parts = [grd.parent / p for p in re.findall(r'<part\s+file="([^"]+)"', text)]
    for path in [grd, *parts]:
        write(path, MESSAGE_RE.sub(rename_message, read(path)))

    after = message_ids(source, grd)
    if len(before) != len(after):
        raise SystemExit(f'{grd}: nombre de messages modifie')
    new_ids = {old: new for old, new in zip(before, after) if old != new}
    if not new_ids:
        raise SystemExit(f'{grd}: aucun message renomme')

    def translate(match):
        old = match.group(2)
        if old not in new_ids:
            return match.group(0)
        return (match.group(1) + new_ids[old] + match.group(3)
                + rename_text(match.group(4)) + match.group(5))

    translated = 0
    for xtb in re.findall(r'<file\s+path="([^"]+\.xtb)"', read(grd)):
        path = grd.parent / xtb
        if path.is_file():
            write(path, TRANSLATION_RE.sub(translate, read(path)))
            translated += 1
    print(f'{relative}: {len(new_ids)} messages renommes, {translated} traductions')


def brand_identity(source):
    theme = source / 'chrome/app/theme/chromium'
    replace_exact(theme / 'BRANDING',
                  'COMPANY_FULLNAME=The Chromium Authors', 'COMPANY_FULLNAME=Claude-Nav')
    text = read(theme / 'BRANDING')
    for key, value in {'COMPANY_SHORTNAME': 'Claude-Nav',
                       'PRODUCT_FULLNAME': NAME,
                       'PRODUCT_SHORTNAME': NAME,
                       'PRODUCT_INSTALLER_FULLNAME': f'{NAME} Installer',
                       'PRODUCT_INSTALLER_SHORTNAME': f'{NAME} Installer'}.items():
        text, count = re.subn(rf'^{key}=[^\r\n]*', f'{key}={value}', text, flags=re.M)
        if count != 1:
            raise SystemExit(f'BRANDING: cle {key} absente')
    write(theme / 'BRANDING', text)

    # Dossier de profil et noms Windows distincts d'un Chromium deja installe.
    modes = source / 'chrome/install_static/chromium_install_modes.h'
    for old, new in (
            ('kProductPathName[] = L"Chromium"', f'kProductPathName[] = L"{NAME}"'),
            ('.base_app_name = L"Chromium"', f'.base_app_name = L"{NAME}"'),
            ('.base_app_id = L"Chromium"', '.base_app_id = L"ClaudeBrowser"'),
            ('L"ChromiumHTM"', 'L"ClaudeHTM"'),
            ('L"Chromium HTML Document"', f'L"{NAME} HTML Document"'),
            ('.direct_launch_url_scheme = "chromium"',
             '.direct_launch_url_scheme = "claude-browser"'),
            ('L"ChromiumPDF"', 'L"ClaudePDF"'),
            ('L"Chromium PDF Document"', f'L"{NAME} PDF Document"')):
        replace_exact(modes, old, new)

    # Le nom que le navigateur utilise pour se relancer lui-meme. Le binaire
    # est renomme a l'assemblage (scripts/package.ps1).
    replace_exact(source / 'chrome/common/chrome_constants.cc',
                  'FPL("chrome.exe")', f'FPL("{EXE}")', count=4)


def brand_images(source):
    from PIL import Image, ImageDraw, ImageFont

    icon = Image.open(ICON).convert('RGBA')
    icon = icon.crop(icon.getchannel('A').getbbox())
    side = max(icon.size)
    square = Image.new('RGBA', (side, side))
    square.paste(icon, ((side - icon.width) // 2, (side - icon.height) // 2))

    def resized(size):
        return square.resize((size, size), Image.LANCZOS)

    def replace_png(path, image=None):
        if not path.is_file():
            raise SystemExit(f'image attendue absente : {path}')
        if image is None:
            with Image.open(path) as old:
                image = resized(old.width)
        image.save(path, 'PNG')

    theme = source / 'chrome/app/theme'
    for size in (16, 24, 48, 64, 128, 256):
        replace_png(theme / f'chromium/product_logo_{size}.png')
    for name in ('Logo.png', 'SmallLogo.png'):
        replace_png(theme / 'chromium/win/tiles' / name)
    for scale in (1, 2):
        folder = theme / f'default_{scale}00_percent/chromium'
        for size in (16, 32):
            replace_png(folder / f'product_logo_{size}.png')
        for suffix, color in (('', (40, 20, 80, 255)), ('_white', (255, 255, 255, 255))):
            path = folder / f'product_logo_name_22{suffix}.png'
            replace_png(path, wordmark(Image, ImageDraw, ImageFont, resized, scale, color))
    sizes = [(s, s) for s in (16, 24, 32, 48, 64, 128, 256)]
    for name in ('chromium.ico', 'app_list.ico'):
        path = theme / 'chromium/win' / name
        if not path.is_file():
            raise SystemExit(f'icone attendue absente : {path}')
        resized(256).save(path, 'ICO', sizes=sizes)


def wordmark(Image, ImageDraw, ImageFont, resized, scale, color):
    """Logo suivi du nom, aux dimensions de l'original (97x22 par echelle)."""
    width, height = 97 * scale, 22 * scale
    image = Image.new('RGBA', (width, height))
    image.paste(resized(height), (0, 0))
    fonts = (r'C:\Windows\Fonts\segoeuib.ttf', 'DejaVuSans-Bold.ttf')
    draw = ImageDraw.Draw(image)
    for size in range(14 * scale, 4, -1):
        for name in fonts:
            try:
                font = ImageFont.truetype(name, size)
                break
            except OSError:
                continue
        else:
            raise SystemExit('aucune police disponible pour le logo')
        if draw.textlength(NAME, font=font) <= width - height - 3 * scale:
            break
    draw.text((height + 3 * scale, height // 2), NAME, font=font, fill=color, anchor='lm')
    return image


def apply(source):
    if (source / STAMP).exists():
        print('identite deja appliquee')
        return
    brand_identity(source)
    brand_images(source)
    for relative in GRD_FILES:
        rename_strings(source, relative)
    (source / STAMP).write_text('ok\n')


def hook(upstream):
    """Insere l'appel a `apply` dans build.py, apres les patches."""
    marker = '    # Check if rust-toolchain folder has been populated'
    call = ("    subprocess.run([sys.executable, str(_ROOT_DIR / 'claude' / 'brand' / 'apply.py'),\n"
            "                    'apply', str(source_tree)], check=True)\n\n")
    replace_exact(upstream / 'build.py', marker, call + marker)


if __name__ == '__main__':
    if len(sys.argv) != 3 or sys.argv[1] not in ('hook', 'apply'):
        raise SystemExit(__doc__)
    {'hook': hook, 'apply': apply}[sys.argv[1]](Path(sys.argv[2]).resolve())
