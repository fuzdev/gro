// An error nothing catches that carries a `Headers` and a `Response`, as its cause and its fields.
const headers = new Headers({ authorization: 'LEAKED' });
const response = new Response(null, { headers });
throw Object.assign(new Error('failed', { cause: headers }), { headers, response });
