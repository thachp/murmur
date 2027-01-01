// Copies the world map from Protomaps into our own storage, one piece at a time, inside Cloudflare.
// Only online while copying: copy.py puts it up with a fresh key and takes it down afterwards.
const FROM = "https://build.protomaps.com/", NAME = /^\d{8}\.pmtiles$/;
export default {
  async fetch(ask, env) {
    if (!env.KEY || ask.method !== "POST" || ask.headers.get("x-key") !== env.KEY) return new Response(null, { status: 404 });
    const q = Object.fromEntries(new URL(ask.url).searchParams);
    if (!NAME.test(q.name || "")) return new Response("bad name", { status: 400 });
    try {
      switch (new URL(ask.url).pathname) {
        case "/start": return Response.json({ id: (await env.MAPS.createMultipartUpload(q.name)).uploadId });
        case "/part": {
          const from = Number(q.from), size = Number(q.size);
          const got = await fetch(FROM + q.name, { headers: { range: `bytes=${from}-${from + size - 1}` } });
          if (got.status !== 206 || Number(got.headers.get("content-length")) !== size) { await got.body?.cancel(); return new Response(`source said ${got.status}`, { status: 502 }); }
          return Response.json(await env.MAPS.resumeMultipartUpload(q.name, q.id).uploadPart(Number(q.n), got.body));
        }
        case "/finish": return Response.json({ size: (await env.MAPS.resumeMultipartUpload(q.name, q.id).complete(await ask.json())).size });
        case "/drop": await env.MAPS.resumeMultipartUpload(q.name, q.id).abort(); return Response.json({});
        // A piece of our copy, to compare with the original.
        case "/read": { const o = await env.MAPS.get(q.name, { range: { offset: Number(q.from), length: Number(q.size) } }); return o ? new Response(o.body) : new Response(null, { status: 404 }); }
        // From now on the apps use this one.
        case "/use": {
          if (!(await env.MAPS.head(q.name))) return new Response("no such map", { status: 404 });
          await env.MAPS.put("latest.txt", q.name, { httpMetadata: { contentType: "text/plain", cacheControl: "no-cache" } });
          return Response.json({});
        }
      }
    } catch (e) { return new Response(String(e), { status: 500 }); }
    return new Response(null, { status: 404 });
  },
};
