"""Build the public WebView2 bootstrapper package or a separate offline installer."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
CONFIG = json.loads((ROOT / 'release.json').read_text(encoding='utf-8-sig'))
BUILD = ROOT / 'build'
RUNTIME = BUILD / 'win-x64'
VERSION = CONFIG['version']
PUBLIC_NAME = 'TongCaiAssistant-Setup-x64'
BOOTSTRAPPER = 'MicrosoftEdgeWebview2Setup.exe'
STANDALONE = 'MicrosoftEdgeWebView2RuntimeInstallerX64.exe'
LANGUAGE = 'TongCai-ChineseSimplified.isl'
MAX_CATALOG = 6_000_000  # PreferenceService.ReadLibraries
MAX_PUBLIC = 64 * 1024 * 1024 - 1  # ReleaseService.SetupLimit


def digest(file):
    with file.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def default_iscc():
    if os.environ.get('TC_ISCC'):
        return Path(os.environ['TC_ISCC'])
    for base in (Path('E:/RJ'), Path(os.environ.get('ProgramFiles(x86)', 'C:/Program Files (x86)')),
                 Path(os.environ.get('LOCALAPPDATA', Path.home() / 'AppData/Local')) / 'Programs'):
        compiler = base / 'Inno Setup 6' / 'ISCC.exe'
        if compiler.is_file():
            return compiler
    return Path(shutil.which('ISCC.exe') or 'ISCC.exe')


def unique_object(pairs):
    result = {}
    for name, value in pairs:
        if name in result:
            raise ValueError('材料库含重复的 JSON 字段')
        result[name] = value
    return result


def invalid_constant(value):
    raise ValueError(f'材料库含无效的 JSON 数值 {value}')


def read_catalog(path):
    if path.drive.startswith('\\\\'):
        raise ValueError('材料库必须是本地 JSON 文件')
    path = path.resolve(strict=True)
    if path.drive.startswith('\\\\') or not path.is_file():
        raise ValueError('材料库必须是本地 JSON 文件')
    with path.open('rb') as stream:
        data = stream.read(MAX_CATALOG + 1)
    if len(data) > MAX_CATALOG:
        raise ValueError('材料库超过桌面程序的 6,000,000 字节限制')
    catalog = json.loads(data.decode('utf-8-sig'), object_pairs_hook=unique_object,
                         parse_constant=invalid_constant)
    if (not isinstance(catalog, dict) or set(catalog) != {'primary', 'revision'}
            or not all(isinstance(item, dict) for item in catalog.values())):
        raise ValueError('材料库顶层必须且只能有 primary 和 revision 两个对象')
    return data


def check_public_libraries(executable):
    # bundle.cjs embeds both JSON objects in workbench.html inside the executable.
    # Check the compiled payload, not the possibly newer source files on disk.
    image = executable.read_bytes()
    decoder = json.JSONDecoder(object_pairs_hook=unique_object, parse_constant=invalid_constant)
    for marker in (b'window.BASELIB=', b'window.TC_INSTALLED='):
        if image.count(marker) != 1:
            raise ValueError('无法唯一定位程序内嵌的材料库，已停止公开打包')
        text = image.partition(marker)[2].decode('utf-8', errors='replace').lstrip()
        library, _ = decoder.raw_decode(text)
        if not isinstance(library, dict) or library.get('publicDemo') is not True:
            raise ValueError('程序内嵌非公开材料库，请在使用演示库的公开源码副本中重新构建程序')


def stage_app(work):
    names = CONFIG['appFiles']
    required = {'统材助手.exe', 'JSZip-LICENSE.md', 'LICENSE.txt', 'NOTICE.txt'}
    if not isinstance(names, list) or not required.issubset(names):
        raise ValueError('appFiles 必须包含程序及 JSZip、WebView2 许可和公告')
    seen = set()
    entries = []
    for name in names:
        part = Path(name)
        key = name.casefold()
        if (not part.parts or part.anchor or part.as_posix() != name or '..' in part.parts
                or re.search(r'[\x00-\x1f<>:"\\|?*{}]', name)
                or any(item.endswith((' ', '.')) for item in part.parts)
                or key in seen or key.startswith('data/') or key.endswith('.tcproj')
                or part.name.casefold() in {'materials.json', 'preferences.json'}):
            raise ValueError(f'appFiles 中存在非法路径、重复文件或用户数据 {name!r}')
        seen.add(key)
        # Documentation lives in the source tree. SDK and JSZip notices come from the build.
        project_doc = name.endswith(('.md', '.txt')) and name not in required
        source_dir = ROOT if project_doc else RUNTIME
        source = (source_dir / part).resolve(strict=True)
        if not source.is_relative_to(source_dir.resolve()) or not source.is_file():
            raise ValueError(f'文件越出来源目录或不是普通文件 {name!r}')
        staged = work / 'app' / part
        staged.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, staged)
        dest = Path('{app}') / part.parent
        entries.append(f'Source: "app\\{part}"; DestDir: "{dest}"; Flags: ignoreversion')
    (work / 'setup-files.iss').write_text('\n'.join(entries) + '\n', encoding='utf-8-sig')


def check_dependencies(work, installer, offline):
    if digest(work / LANGUAGE) != CONFIG['languageSha256']:
        raise ValueError('Inno 简体中文语言文件与 release.json 的校验值不一致')
    if (installer.stat().st_size >= 50_000_000) != offline:
        raise ValueError('WebView2 引导程序和完整离线运行库不可混用')
    # Check the same private copies ISCC reads, without executing a .ps1 or changing policy.
    check = r"""
$ErrorActionPreference = 'Stop'
$sig = Get-AuthenticodeSignature -LiteralPath $env:TC_RUNTIME
if ($sig.Status -ne 'Valid' -or $sig.SignerCertificate.Subject -notmatch '(^|,\s*)CN=Microsoft Corporation(,|$)') { exit 2 }
$info = (Get-Item -LiteralPath $env:TC_RUNTIME).VersionInfo
if ($info.OriginalFilename -ne 'MicrosoftEdgeUpdateSetup.exe' -or $info.ProductName -ne 'Microsoft Edge Update') { exit 3 }
if ((Get-Item -LiteralPath $env:TC_DESKTOP).VersionInfo.FileVersion -ne $env:TC_EXPECTED) { exit 4 }
"""
    result = subprocess.run(
        ['powershell.exe', '-NoProfile', '-NonInteractive', '-Command', check],
        env=dict(os.environ, TC_RUNTIME=str(installer), TC_DESKTOP=str(work / 'app/统材助手.exe'),
                 TC_EXPECTED=VERSION + '.0.0'), creationflags=subprocess.CREATE_NO_WINDOW)
    if result.returncode:
        raise ValueError({2: 'WebView2 安装程序缺少有效的 Microsoft Corporation 签名',
                          3: '文件不是 Microsoft Edge Update 安装程序',
                          4: '统材助手.exe 文件版本与 release.json 不一致'}.get(
                              result.returncode, '无法验证 Windows 文件签名及版本'))


def package(args, work):
    major, minor = map(int, VERSION.split('.'))
    basename = f'统材助手-{VERSION}-离线安装-x64' if args.offline else PUBLIC_NAME
    installer = work / (STANDALONE if args.offline else BOOTSTRAPPER)
    info = [f'#define TCVersion "{VERSION}"', f'#define TCVersionHi {major * 65536 + minor}',
            f'#define OutputName "{basename}"', f'#define RuntimeInstaller "{installer.name}"']
    if args.offline:
        info.append('#define TCOffline')
        if args.catalog:
            (work / 'materials.json').write_bytes(read_catalog(args.catalog))
            info.append('#define TCCatalog')
    stage_app(work)
    if not args.offline:
        check_public_libraries(work / 'app/统材助手.exe')
    shutil.copyfile(ROOT / 'installer/TongCai.iss', work / 'TongCai.iss')
    shutil.copyfile(BUILD / 'tc.ico', work / 'tc.ico')
    shutil.copyfile(args.language or args.downloads / LANGUAGE, work / LANGUAGE)
    shutil.copyfile(args.downloads / installer.name, installer)
    check_dependencies(work, installer, args.offline)
    (work / 'setup-info.iss').write_text('\n'.join(info) + '\n', encoding='utf-8-sig')
    result = subprocess.run([str(args.iscc.resolve()), '/Q', 'TongCai.iss'], cwd=work,
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            creationflags=subprocess.CREATE_NO_WINDOW)
    log = result.stdout.decode('utf-8-sig', errors='replace')
    (BUILD / 'packager.log').write_text(log, encoding='utf-8')
    if log.strip():
        print(log[-2300:])
    result.check_returncode()
    built = work / (basename + '.exe')
    if not built.is_file() or built.stat().st_size <= installer.stat().st_size:
        raise RuntimeError('未找到完整的安装程序')
    if not args.offline and built.stat().st_size > MAX_PUBLIC:
        raise ValueError('公开安装程序超过自动更新允许的大小')
    target = BUILD / 'setup' / built.name
    target.parent.mkdir(exist_ok=True)
    built.replace(target)
    print(installer.name, digest(installer))
    print(target, target.stat().st_size, digest(target))


def main():
    downloads = Path('E:/RJ/Downloads')
    if not downloads.is_dir():
        downloads = Path.home() / 'Downloads'
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument('--iscc', type=Path, default=default_iscc(), help='Inno Setup 6 的 ISCC.exe 路径')
    parser.add_argument('--downloads', type=Path, default=Path(os.environ.get('TC_DOWNLOADS', downloads)),
                        help='微软 WebView2 安装程序和简体中文语言文件目录')
    parser.add_argument('--language', type=Path, help='单独指定已核对 SHA-256 的简体中文 .isl 文件')
    parser.add_argument('--offline', action='store_true', help='改用完整 x64 离线运行库')
    parser.add_argument('--catalog', type=Path, help='仅离线版可选的本地材料库 JSON')
    args = parser.parse_args()
    if args.catalog and not args.offline:
        parser.error('--catalog 只能与 --offline 一起使用')
    if not re.fullmatch(r'[0-9]+\.[0-9]+', VERSION):
        parser.error('版本号格式无效')
    if not args.iscc.is_file():
        parser.error('未找到 Inno Setup 6 编译器，请通过 --iscc 指定 ISCC.exe')
    # The public and offline builds never share an include file or a catalog.
    try:
        with tempfile.TemporaryDirectory(prefix='package-', dir=BUILD) as temp:
            package(args, Path(temp))
    except (OSError, ValueError, RuntimeError, subprocess.CalledProcessError) as error:
        parser.error(str(error))


if __name__ == '__main__':
    main()
