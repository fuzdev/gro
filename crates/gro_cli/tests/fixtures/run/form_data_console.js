// What the console prints of a `FormData`: each hidden entry's value as `<redacted>`, by every way
// a value is printed, a file by its name, size, and type, and what a program that calls the
// printing itself is handed.
const SECRET = 'LEAKED';
const hidden = [
	'password',
	'Password',
	'new-password',
	'user[password]',
	'passwd',
	'passphrase',
	'csrf_token',
	'accessToken',
	'client_secret',
	'secrets',
	'Authorization',
	'cookie',
	'x-api-key',
	'api_key',
	'apiKey',
	'apikey',
	'api-keys',
	'api_keys',
	'pass',
	'pwd',
	'PASS',
	'user[pass]',
	'db_pwd',
	'DB_PASS',
	'userPass',
	'userPwdHash',
	'passKey',
	'SMTPPass',
	'pass2',
	'a pass',
	'key',
	'KEY',
	'api.key',
	'publicKey',
	'sort_key',
	'AWSAccessKeyId',
	'sig',
	'X-Amz-Signature',
	'jwt',
	'bearer',
	'otp',
	'session',
	'sessionId',
	'connect.sid',
	// found anywhere
	'accesskey',
	'SharedAccountkey',
	'PRIVATEKEY',
	'secretkey',
	'X-Amz-Credential',
	'credentials',
	'JSESSIONID',
	'code_verifier',
	'client_assertion',
	'codeVerifier',
	'clientAssertion',
	'PHPSESSID',
	'sessid',
	'SAMLResponse'
];
// each holds a hidden word that isn't a word of it, or none
const shown = [
	'passenger',
	'Passenger',
	'compass',
	'bypass',
	'BYPASS',
	'DBPASS',
	'userPassenger',
	'passport',
	'pwdx',
	'p-ass',
	'\u00e9pass',
	'pass\u00e9',
	'pin',
	'card',
	'code',
	'verifier',
	'assertion',
	'keyword',
	'keyboard',
	'monkey',
	'MONKEY',
	'sigma',
	'design',
	'signatures',
	'jwts',
	'forbearer',
	'hotpot',
	'obsession',
	'inside',
	'side',
	'city',
	''
];
const form = new FormData();
for (const name of hidden) form.append(name, SECRET);
for (const name of shown) form.append(name, 'shown');
console.log(form);

const some = new FormData();
some.append('a', '1');
some.append('a', '2');
some.append('token', SECRET);
some.append('token', new File(['abc'], 'token.txt', { type: 'text/plain' }));
console.log(some);
console.log(new FormData(), { some }, [some]);
console.log({ a: { b: { c: { d: { e: some } } } } });
console.log({ a: { b: { c: { d: { e: { f: some } } } } } });
console.log('%o %O %s %j', some, some, some, some);
console.log(new Proxy(some, {}), new (class Mine extends FormData {})());
console.log(Object.create(FormData.prototype), FormData.prototype);
console.table(some);
console.table(new URLSearchParams({ a: '1' }));
console.error(some);
const received = await new Response(
	[
		`--B\r\nContent-Disposition: form-data; name="password"\r\n\r\n${SECRET}\r\n`,
		'--B\r\nContent-Disposition: form-data; name="f"; filename="f.txt"\r\n\r\nabc\r\n',
		'--B--\r\n'
	].join(''),
	{ headers: { 'content-type': 'multipart/form-data; boundary=B' } }
).formData();
console.log(received);
console.table(received);
const short = new FormData();
short.append('secret', SECRET);
console.log(short, new Response(short).bodyUsed);

// the hook is any program's to call, and hands it what's printed, not the values
/** @type {Array<unknown>} */
const handed = [];
/** @type {any} */ (short)[Symbol.for('Deno.privateCustomInspect')](
	(/** @type {unknown} */ value) => void handed.push(value),
	undefined
);
console.log(handed.length, handed[0], typeof handed[1], short.get('secret') === SECRET);
