"""Run the self-contained .NET Framework store/config/update checks in temporary directories."""
import os
from pathlib import Path
import subprocess
import tempfile

root = Path(__file__).resolve().parents[1]
compiler = Path(os.environ["WINDIR"])/"Microsoft.NET/Framework64/v4.0.30319/csc.exe"
suite = {
    "StoreChecks":["ProjectStore"],
    "SettingsChecks":["ProjectStore","PreferenceService"],
    "ReleaseChecks":["ReleaseService"],
}
with tempfile.TemporaryDirectory(prefix="TongCaiTests-") as folder:
    for test,sources in suite.items():
        exe=Path(folder)/(test+".exe")
        args=[str(compiler),"/nologo","/codepage:65001","/langversion:5","/warnaserror+",
              "/platform:x64","/r:System.Net.Http.dll","/r:System.Web.Extensions.dll",
              "/out:"+str(exe)]
        args+=[str(root/"desktop"/(name+".cs")) for name in sources]
        args+=[str(root/"tests"/(test+".cs"))]
        subprocess.run(args,check=True,creationflags=subprocess.CREATE_NO_WINDOW)
        params=[str(exe)]
        if test!="ReleaseChecks":params.append(str(Path(folder)/test))
        result=subprocess.run(params,check=True,encoding="utf8",stdout=subprocess.PIPE,creationflags=subprocess.CREATE_NO_WINDOW)
        count=sum(line.startswith("PASS ") for line in result.stdout.splitlines())
        if not count:
            raise RuntimeError(test+" did not run any assertions")
        print(test,count,"passed")
