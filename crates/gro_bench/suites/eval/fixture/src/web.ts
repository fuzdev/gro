/**
 * Phase 4: nginx in front of the service, with TLS from certbot.
 *
 * The first certificate comes from certbot's standalone mode, which stops
 * nginx briefly on a fresh host; renewal then switches to the webroot, so it
 * runs unattended while nginx serves.
 *
 * @module
 */

import type { ZapBuilder } from '@fuzdev/zap/zap.ts';
import {
	NGINX_CONF_PATH,
	NGINX_VALIDATE,
	RATE_LIMIT_ZONE,
	SSL_PARAMS_PATH,
	limit_conn_directives,
	limit_zones,
	nginx_config_verify,
	ssl_params
} from '@fuzdev/zap/recipe_nginx.ts';
import {
	debian_nginx_catch_all,
	debian_nginx_conf,
	debian_nginx_spa_site
} from '@fuzdev/zap/recipe_debian_nginx.ts';
import {
	debian_certbot_reload_nginx_hook,
	debian_certbot_standalone_issue
} from '@fuzdev/zap/recipe_debian_certbot.ts';
import { certbot_webroot_switch } from '@fuzdev/zap/recipe_certbot.ts';
import { spa_csp } from '@fuzdev/zap/recipe_csp.ts';

import { ACME_WEBROOT, CURRENT_LINK, PORT, WORKER_PORT } from './host.ts';
import { ID } from './ids.ts';

/**
 * The site's CSP: the recipe's baseline with `'wasm-unsafe-eval'`, plus the
 * WebSocket and the media host, named by the template's `{{domain}}`, since a
 * template takes no reference.
 */
const CSP = spa_csp({
	wasm_unsafe_eval: true,
	websocket: 'wss://{{domain}}',
	img_src_extra: ['https://media.{{domain}}']
});

/** The site's connection caps, which a block proxying to a backend repeats. */
const LIMIT_CONN = limit_conn_directives()
	.map((directive) => `        ${directive}`)
	.join('\n');

/** The worker's status page and the upload endpoint, beside the recipe's locations. */
const EXTRA_LOCATIONS = `    # The worker's status, for the operators' dashboard.
    location = /api/worker/status {
        limit_req zone=${RATE_LIMIT_ZONE} burst=5 nodelay;
${LIMIT_CONN}
        proxy_pass http://127.0.0.1:${WORKER_PORT};
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $remote_addr;
    }

    # Uploads carry larger bodies than the API's default.
    location /api/uploads {
        limit_req zone=${RATE_LIMIT_ZONE} burst=10 nodelay;
${LIMIT_CONN}
        client_max_body_size 25m;
        proxy_pass http://127.0.0.1:{{port}};
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $remote_addr;
        proxy_request_buffering off;
    }`;

export const declare_web = (zap: ZapBuilder): void => {
	const domain = zap.env('DEPLOY_DOMAIN');
	const email = zap.env('CERTBOT_EMAIL');
	const mirror = zap.env('MIRROR_DOMAIN');
	const expected_addresses = [zap.env('DEPLOY_HOST')];

	zap.directory({
		id: 'acme-webroot',
		name: 'The ACME challenge webroot',
		path: ACME_WEBROOT,
		mode: '755',
		owner: 'root',
		group: 'root'
	});
	zap.script({
		id: ID.certbot_issue,
		name: 'Issue the certificate (standalone, first time only)',
		...debian_certbot_standalone_issue({
			domain,
			extra_domains: [mirror],
			email,
			expected_addresses
		}),
		depends_on: ['package-nginx', 'package-certbot']
	});
	const reload_hook = debian_certbot_reload_nginx_hook();
	zap.file({
		id: ID.certbot_reload_hook,
		name: 'Reload nginx after a certificate renews',
		...reload_hook,
		depends_on: ['package-certbot']
	});
	zap.script({
		id: ID.certbot_webroot,
		name: 'Renew from the webroot from now on',
		...certbot_webroot_switch({
			domain,
			extra_domains: [mirror],
			email,
			expected_addresses,
			webroot: ACME_WEBROOT,
			deploy_hook: reload_hook
		}),
		depends_on: ['acme-webroot', ID.nginx_service, ID.certbot_reload_hook]
	});

	zap.file({
		id: ID.nginx_ssl_params,
		name: 'TLS parameters',
		path: SSL_PARAMS_PATH,
		content: { type: 'inline', content: ssl_params({ session_cache_zone: 'fuz_app_SSL' }) },
		mode: '644',
		triggers: [ID.nginx_service],
		validate: NGINX_VALIDATE,
		depends_on: ['package-nginx']
	});
	zap.file({
		id: ID.nginx_conf,
		name: 'nginx.conf, with the worker limits the connection caps need',
		path: NGINX_CONF_PATH,
		content: { type: 'inline', content: debian_nginx_conf() },
		mode: '644',
		triggers: [ID.nginx_service],
		validate: NGINX_VALIDATE,
		depends_on: ['package-nginx']
	});
	zap.file({
		id: ID.nginx_limits,
		name: 'The limit zones',
		path: '/etc/nginx/conf.d/limits.conf',
		content: {
			type: 'inline',
			content: limit_zones({ rate: '20r/s', size: '20m', conn_size: '20m' })
		},
		mode: '644',
		triggers: [ID.nginx_service],
		validate: NGINX_VALIDATE,
		depends_on: ['package-nginx']
	});
	zap.file({
		id: ID.nginx_site,
		name: 'The site',
		path: '/etc/nginx/sites-enabled/harbor.conf',
		content: debian_nginx_spa_site({
			domain,
			port: PORT,
			root: `${CURRENT_LINK}/build`,
			csp: CSP,
			ssl: 'certbot',
			hsts: { include_subdomains: true },
			client_max_body_size: '2m',
			api_burst: 40,
			extra_locations: EXTRA_LOCATIONS,
			acme_webroot: ACME_WEBROOT,
			redirect_domains: [mirror]
		}),
		mode: '644',
		triggers: [ID.nginx_service],
		validate: NGINX_VALIDATE,
		depends_on: [ID.certbot_issue, ID.nginx_conf, ID.nginx_ssl_params, ID.nginx_limits]
	});
	const nginx_catch_all = debian_nginx_catch_all({ ssl: 'certbot' });
	zap.script({
		id: ID.nginx_remove_default,
		name: "Remove nginx's default site",
		...nginx_catch_all.remove_default,
		depends_on: ['package-nginx']
	});
	zap.file({
		id: ID.nginx_catch_all,
		name: 'Any other host name gets no answer',
		...nginx_catch_all.catch_all,
		mode: '644',
		triggers: [ID.nginx_service],
		depends_on: [ID.nginx_remove_default, ID.certbot_issue]
	});
	zap.verify({
		id: ID.nginx_verify,
		name: 'The nginx config is valid',
		...nginx_config_verify(),
		depends_on: [ID.nginx_site, ID.nginx_catch_all]
	});
	zap.service({
		id: ID.nginx_service,
		name: 'nginx running',
		service: 'nginx',
		enabled: true,
		running: true,
		reload_on: [
			ID.nginx_conf,
			ID.nginx_site,
			ID.nginx_ssl_params,
			ID.nginx_limits,
			ID.nginx_catch_all
		],
		depends_on: [ID.nginx_verify]
	});
};
