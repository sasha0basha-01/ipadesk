#!/bin/bash
# Собирает утилиты для работы с iPhone из исходников (macOS 11 и новее) и
# скачивает официальный ipatool. Результат: target/tools/{bin,lib,licenses,sources}.
# Нужны: Xcode Command Line Tools, pkg-config, cmake.
set -euo pipefail
cd "$(dirname "$0")/.."
out="$PWD/target/tools"
stamp="$out/$(shasum -a 256 packaging/build-tools.sh | cut -c1-16).done"
[ -f "$stamp" ] && { echo "Утилиты уже собраны: $out"; exit 0; }
for t in cmake pkg-config; do
  command -v "$t" >/dev/null || { echo "Нужна программа $t: brew install cmake pkgconf" >&2; exit 1; }
done

export MACOSX_DEPLOYMENT_TARGET=11.0
case "$(uname -m)" in
  arm64) ipa_arch=arm64; ipa_sum=289900f27cad996739d1a7a4e093f4d1729560ee5392612ba161933b97e4aef0; ssl=darwin64-arm64-cc ;;
  *) ipa_arch=amd64; ipa_sum=539e49b8bdcc7cb1346305face853836c782997d577953bfbaed1433e9b17503; ssl=darwin64-x86_64-cc ;;
esac
limd=https://github.com/libimobiledevice
sources="
4319a1c0941d8f6613246d107943a153b54cc0cfc55ae40ab735a1fe253b915e $limd/libplist/releases/download/2.9.0/libplist-2.9.0.tar.bz2
920ce01382a32695f49b23292b4979a03f0afd16c58e8755d8b7f41804acc1a9 $limd/libimobiledevice-glue/releases/download/1.3.3/libimobiledevice-glue-1.3.3.tar.bz2
5546f1aba1c3d1812c2b47d976312d00547d1044b84b6a461323c621f396efce $limd/libusbmuxd/releases/download/2.1.1/libusbmuxd-2.1.1.tar.bz2
db7aa8129d942ab176391eb8e175f7bf514fedf738adf7a757e85025bbf28796 $limd/libtatsu/releases/download/1.2.0/libtatsu-1.2.0.tar.bz2
23cc0077e221c7d991bd0eb02150a0d49199bcca1ddf059edccee9ffd914939d $limd/libimobiledevice/releases/download/1.4.0/libimobiledevice-1.4.0.tar.bz2
26115288e50d003bbb7d23c05441c54ea69b255974303bfd44fef6943e042f94 $limd/ideviceinstaller/releases/download/1.2.0/ideviceinstaller-1.2.0.tar.bz2
c40062022a1963c80573d48f6070792297cecd7c6bffe3aefcac0d8b9bee8913 https://libzip.org/download/libzip-1.12.1.tar.xz
809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03 https://github.com/openssl/openssl/releases/download/openssl-3.5.10/openssl-3.5.10.tar.gz
$ipa_sum https://github.com/majd/ipatool/releases/download/v2.8.3/ipatool-2.8.3-macos-$ipa_arch.tar.gz"

mkdir -p "$out/sources"
fetch() {
  local f="$out/sources/${3:-$(basename "$2")}"
  [ -f "$f" ] || curl -sfL --retry 3 -o "$f" "$2"
  echo "$1  $f" | shasum -a 256 -c - >/dev/null || { echo "Не сошлась контрольная сумма: $f" >&2; return 1; }
}
while read -r sum url; do [ -z "$sum" ] || fetch "$sum" "$url"; done <<< "$sources"
fetch 3466fcf0483597283e184031a9f1f0d142d7f41004452cf7714182742a503a95 https://raw.githubusercontent.com/majd/ipatool/v2.8.3/LICENSE ipatool-LICENSE

# Временная папка без имени пользователя: пути сборки попадают внутрь программ.
work=$(mktemp -d /private/tmp/ipadesk-build.XXXXXX)
trap 'rm -rf "$work"' EXIT
p="$work/prefix"
cd "$work"
for f in "$out"/sources/*.tar.*; do
  mkdir -p "$work/$(basename "$f" | sed 's/-[0-9].*//')"
  tar xf "$f" -C "$work/$(basename "$f" | sed 's/-[0-9].*//')"
done
export PKG_CONFIG_PATH="" PKG_CONFIG_LIBDIR="$p/lib/pkgconfig"
export CFLAGS="-O2 -Wunguarded-availability-new" CXXFLAGS="-O2 -Wunguarded-availability-new"
export libcurl_CFLAGS=" " libcurl_LIBS="-lcurl"

quiet() { local log="$work/$1.log"; shift; "$@" > "$log" 2>&1 || { tail -40 "$log" >&2; return 1; }; }
auto() { # имя, затем параметры configure
  local name=$1; shift
  echo "Собираю $name"
  (cd "$work/$name"/* && quiet "$name-conf" ./configure --prefix="$p" --disable-static --without-cython "$@" \
    && quiet "$name-make" make -j6 && quiet "$name-inst" make install)
}
openssl_build() {
  echo "Собираю openssl"
  cd "$work/openssl"/*
  quiet ssl-conf ./Configure $ssl no-shared no-tests no-docs no-apps no-module --prefix="$p" --libdir=lib --openssldir=/private/etc/ssl
  quiet ssl-make make -j6
  quiet ssl-inst make install_dev
}
libzip_build() {
  echo "Собираю libzip"
  quiet zip-conf cmake -S "$work/libzip"/* -B "$work/zipb" -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$p" -DCMAKE_INSTALL_LIBDIR=lib \
    -DBUILD_SHARED_LIBS=OFF -DBUILD_TOOLS=OFF -DBUILD_REGRESS=OFF -DBUILD_OSSFUZZ=OFF -DBUILD_EXAMPLES=OFF -DBUILD_DOC=OFF \
    -DENABLE_BZIP2=OFF -DENABLE_LZMA=OFF -DENABLE_ZSTD=OFF -DENABLE_OPENSSL=OFF -DENABLE_GNUTLS=OFF -DENABLE_MBEDTLS=OFF -DENABLE_COMMONCRYPTO=OFF
  quiet zip-make cmake --build "$work/zipb" -j4
  quiet zip-inst cmake --install "$work/zipb"
}
(set -e; openssl_build) & a=$!
(set -e; libzip_build) & b=$!
auto libplist
auto libimobiledevice-glue
auto libusbmuxd
auto libtatsu
wait $a; wait $b
auto libimobiledevice
LIBS=-lz auto ideviceinstaller

rm -rf "$out/bin" "$out/lib" "$out/licenses"
mkdir -p "$out/bin" "$out/lib" "$out/licenses"
for t in idevice_id ideviceinfo ideviceinstaller; do cp "$p/bin/$t" "$out/bin/"; done
cp ipatool/bin/ipatool-* "$out/bin/ipatool"
# libtatsu нужна только для сборки: готовые программы её не подключают.
for l in libplist-2.0 libimobiledevice-glue-1.0 libusbmuxd-2.0 libimobiledevice-1.0; do
  real=$(otool -D "$p/lib/$l.dylib" | tail -1)
  cp -L "$real" "$out/lib/$(basename "$real")"
  # Под этим именем библиотеку ищет сама IPA Desk (src/wifi.rs).
  [ "$(basename "$real")" = "$l.dylib" ] || ln -sf "$(basename "$real")" "$out/lib/$l.dylib"
done
for f in "$out"/lib/*.dylib "$out"/bin/idevice*; do
  [ -L "$f" ] && continue
  chmod u+w "$f"
  case "$f" in *.dylib) install_name_tool -id "@rpath/$(basename "$f")" "$f" 2>/dev/null ;; esac
  otool -L "$f" | awk -v p="$p" 'NR>1 && index($1,p)==1 {print $1}' | while read -r dep; do
    install_name_tool -change "$dep" "@loader_path/../lib/$(basename "$dep")" "$f" 2>/dev/null
  done
  codesign --force --sign - "$f" 2>/dev/null
done
for d in libplist libimobiledevice-glue libusbmuxd libimobiledevice ideviceinstaller libzip openssl; do
  mkdir -p "$out/licenses/$d"
  find "$work/$d" -maxdepth 2 -type f \( -name 'COPYING*' -o -name 'LICENSE*' \) -exec cp {} "$out/licenses/$d/" \;
done
mkdir -p "$out/licenses/ipatool"
cp "$out/sources/ipatool-LICENSE" "$out/licenses/ipatool/LICENSE"
grep -hE 'is only available on' "$work"/*.log | sort -u | head || true
touch "$stamp"
echo "Утилиты собраны: $out"
