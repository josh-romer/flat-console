// Cloudflare Pages "advanced mode" worker.
//
// Serves the static Ratzilla bundle and proxies /api/* to the FlatMMO
// origins (which send no CORS headers, so the browser can't call them
// directly). Responses are cached at the Cloudflare edge so demo traffic
// barely touches the indie game's servers.

const ROUTES = [
  { prefix: "/api/market/", upstream: "https://market.flatmmo.com/market/", ttl: 30 },
  { prefix: "/api/data/", upstream: "https://flatmmo.com/data/", ttl: 21600 },
  { prefix: "/api/img/", upstream: "https://flatmmo.com/images/", ttl: 604800 },
];

export default {
  async fetch(request, env, ctx) {
    const url = new URL(request.url);
    const route = ROUTES.find((r) => url.pathname.startsWith(r.prefix));
    if (!route) {
      return env.ASSETS.fetch(request);
    }
    if (request.method !== "GET") {
      return new Response("method not allowed", { status: 405 });
    }

    const upstreamUrl =
      route.upstream + url.pathname.slice(route.prefix.length) + url.search;
    const cacheKey = new Request(upstreamUrl, { method: "GET" });
    const cache = caches.default;

    let response = await cache.match(cacheKey);
    if (response) {
      return response;
    }

    const upstream = await fetch(upstreamUrl, {
      headers: {
        "User-Agent":
          "flat-console-web/0.1 (demo proxy, edge-cached; https://github.com/josh-romer/flat-console)",
      },
    });
    response = new Response(upstream.body, upstream);
    response.headers.set("Cache-Control", `public, max-age=${route.ttl}`);
    ctx.waitUntil(cache.put(cacheKey, response.clone()));
    return response;
  },
};
