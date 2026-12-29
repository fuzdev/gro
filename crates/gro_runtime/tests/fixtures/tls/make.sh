#!/bin/sh
# Makes the certificates beside this, by OpenSSL 3.4 or later: `sh make.sh`. Each
# is good from 2000 to 9999 but the two whose dates are what's wrong with them, so
# none comes to expire under a test. All but the authorities have one key,
# `server.key`, which guards nothing. The authorities' are thrown away, so they're
# made together or not at all.
set -eu
cd "$(dirname "$0")"
keys=$(mktemp -d)
trap 'rm -r "$keys"' EXIT
from=20000101000000Z
to=99991231235959Z

new_key() {
	openssl genpkey -quiet -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$1"
}

# <name> <subject>: an authority
authority() {
	new_key "$keys/$1.key"
	openssl req -x509 -new -key "$keys/$1.key" -subj "/CN=$2" -not_before $from -not_after $to \
		-addext keyUsage=critical,keyCertSign -out "$keys/$1.crt"
}

# <name> <authority> <subject>: an authority under it
authority_under() {
	new_key "$keys/$1.key"
	printf 'basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign\n' >"$keys/extensions"
	openssl req -new -key "$keys/$1.key" -subj "/CN=$3" |
		openssl x509 -req -CA "$keys/$2.crt" -CAkey "$keys/$2.key" -extfile "$keys/extensions" \
			-not_before $from -not_after $to -out "$keys/$1.crt" 2>/dev/null
}

# <name> <authority> <names> <purpose> [<from> <to>]: a certificate it signs
certificate() {
	printf 'subjectAltName=%s\nextendedKeyUsage=%s\nbasicConstraints=critical,CA:FALSE\n' \
		"$3" "$4" >"$keys/extensions"
	openssl req -new -key server.key -subj "/CN=$1" |
		openssl x509 -req -CA "$keys/$2.crt" -CAkey "$keys/$2.key" -extfile "$keys/extensions" \
			-not_before "${5:-$from}" -not_after "${6:-$to}" -out "$1.crt" 2>/dev/null
}

here=DNS:localhost,DNS:a.test,IP:127.0.0.1,IP:::1
new_key server.key
authority authority 'gro test authority'
authority stranger 'an authority nobody trusts'
authority_under intermediate authority 'an authority under the first'
cp "$keys/authority.crt" authority.crt
certificate server authority $here serverAuth
certificate expired authority $here serverAuth $from 20010101000000Z
certificate early authority $here serverAuth 99980101000000Z $to
certificate other_name authority DNS:other.test,IP:127.0.0.9 serverAuth
certificate client authority $here clientAuth
certificate stranger stranger $here serverAuth
certificate unchained intermediate $here serverAuth
cat unchained.crt "$keys/intermediate.crt" >chained.crt
# as `openssl req -x509` makes one for a development server, an authority's own
openssl req -x509 -new -key server.key -subj /CN=localhost -not_before $from -not_after $to \
	-addext "subjectAltName=$here" -out self_signed.crt
# as its owner makes one for itself alone, a client's and no authority's
openssl req -x509 -new -key server.key -subj /CN=localhost -not_before $from -not_after $to \
	-addext "subjectAltName=$here" -addext basicConstraints=critical,CA:FALSE \
	-addext extendedKeyUsage=clientAuth -out self_client.crt
