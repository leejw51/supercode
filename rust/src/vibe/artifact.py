# Runs with -I -S in the existing remote project sandbox. Only root basenames
# validated by the controller reach this helper. Never follow a destination.
import base64
import hashlib
import os
import stat
import sys
import tempfile

name = sys.argv[1]
if len(sys.argv) == 2:
    with os.fdopen(os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as f:
        info = os.fstat(f.fileno())
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or info.st_size > 8192:
            raise ValueError()
        data = f.read(8193)
        if len(data) != info.st_size:
            raise ValueError()
        print(base64.b64encode(data).decode("ascii"))
else:
    data = base64.b64decode(sys.argv[2], validate=True)
    digest = hashlib.sha3_256(data).hexdigest()
    if digest != sys.argv[3] or len(data) > 8192:
        raise ValueError()
    with tempfile.NamedTemporaryFile(dir=".") as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())
        f.seek(0)
        if f.read() != data:
            raise ValueError()
        os.link(f.name, name, follow_symlinks=False)
        if not os.path.samestat(os.fstat(f.fileno()), os.lstat(name)):
            raise ValueError()
    print(digest)
