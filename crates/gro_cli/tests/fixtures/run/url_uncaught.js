const url = new URL('https://user:LEAKED@x.test/');
throw Object.assign(new Error('failed', { cause: url }), { url, params: url.searchParams });
