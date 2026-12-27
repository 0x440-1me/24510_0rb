/*
 * probe.js - ORB FARM status probe, injected into the Discord renderer over CDP.
 *
 * It resolves the same internal REST client the upstream payload resolves
 * (historical fingerprint first, scored method scan second) and exposes:
 *
 *   window.__orbFarmProbe()   -> { ok, via, at, quests: [...] }
 *   window.__orbFarmClaim(id) -> { ok, status, url? }
 *
 * The probe only reads. It never enrolls, completes, or claims anything unless
 * ORB FARM explicitly calls the claim helper for a completed quest.
 */
(() => {
  if (typeof window.__orbFarmProbe === "function" && window.__orbFarmProbeVersion === 4) return;

  const SUPPORTED = [
    "WATCH_VIDEO",
    "WATCH_VIDEO_ON_MOBILE",
    "PLAY_ON_DESKTOP",
    "STREAM_ON_DESKTOP",
    "PLAY_ACTIVITY",
  ];

  const webpackRequire = () => {
    try {
      const chunk = window.webpackChunkdiscord_app;
      if (!chunk) return null;
      const req = chunk.push([[Math.random().toString(36)], {}, (r) => r]);
      try {
        chunk.pop();
      } catch {
        /* the registry can be swapped while chunks load */
      }
      return req || null;
    } catch {
      return null;
    }
  };

  const findApi = () => {
    const req = webpackRequire();
    const modules = req && req.c ? Object.values(req.c) : [];

    for (const m of modules) {
      try {
        const e = m && m.exports;
        if (e && e.Bo && typeof e.Bo.get === "function" && typeof e.Bo.post === "function") {
          return { api: e.Bo, via: "fingerprint" };
        }
      } catch {
        /* not this module */
      }
    }

    let best = null;
    let bestScore = 0;
    const weights = [
      ["get", 2],
      ["post", 2],
      ["put", 1],
      ["patch", 1],
      ["del", 1],
    ];

    for (const m of modules) {
      let e;
      try {
        e = m && m.exports;
      } catch {
        continue;
      }
      if (!e || (typeof e !== "object" && typeof e !== "function")) continue;
      const candidates = [e];
      try {
        for (const key of Object.keys(e)) {
          let value;
          try {
            value = e[key];
          } catch {
            continue;
          }
          if (value && (typeof value === "object" || typeof value === "function")) {
            candidates.push(value);
          }
        }
      } catch {
        /* ignore exotic exports */
      }
      for (const c of candidates) {
        let score = 0;
        for (const [method, weight] of weights) {
          try {
            if (typeof c[method] === "function") score += weight;
          } catch {
            /* ignore throwing getters */
          }
        }
        if (score >= 4 && score > bestScore) {
          bestScore = score;
          best = c;
        }
      }
    }

    return best ? { api: best, via: "scan" } : null;
  };

  const num = (v) => (typeof v === "number" && Number.isFinite(v) ? v : null);
  const iso = (v) => (typeof v === "string" && v ? v : null);

  const taskOf = (q) => {
    const configs = [q?.config?.task_config_v2, q?.config?.task_config];
    const cfg =
      configs.find((c) => c?.tasks && Object.keys(c.tasks).length > 0) ??
      configs.find(Boolean);
    const tasks = cfg?.tasks ?? {};
    const names = Object.keys(tasks);
    const name = SUPPORTED.find((n) => tasks[n] != null) ?? names[0] ?? "";
    return {
      name,
      target: num(tasks?.[name]?.target) ?? 0,
      supported: SUPPORTED.includes(name),
    };
  };

  const progressOf = (q, task) => {
    const entry = q?.user_status?.progress?.[task];
    if (typeof entry === "number") return entry;
    if (typeof entry?.value === "number") return entry.value;
    if (typeof q?.user_status?.stream_progress_seconds === "number") {
      return q.user_status.stream_progress_seconds;
    }
    return 0;
  };

  const rewardOf = (q) => {
    // Current Discord quests: config.rewards_config.rewards[] with orb_quantity.
    const list = q?.config?.rewards_config?.rewards;
    if (Array.isArray(list)) {
      let orbs = null;
      for (const r of list) {
        const qty = num(r?.orb_quantity) ?? num(r?.orb_amount) ?? num(r?.reward_amount);
        if (qty != null) orbs = (orbs ?? 0) + qty;
      }
      if (orbs != null) return { amount: orbs, type: "ORB" };
    }
    // Older shapes: config.reward_config.reward_amount / amount.
    const cfg = q?.config ?? {};
    const rc = cfg.reward_config ?? {};
    const amount =
      num(rc.reward_amount) ?? num(rc.amount) ?? num(cfg.reward_amount) ?? num(rc.orb_amount);
    const type = iso(rc.reward_type) ?? iso(rc.type) ?? iso(cfg.reward_type) ?? "";
    return { amount, type };
  };

  window.__orbFarmProbe = async () => {
    try {
      const found = findApi();
      if (!found) {
        return { ok: false, error: "Discord REST client not found in webpack", at: Date.now() };
      }
      const resp = await found.api.get({ url: "/quests/@me", rejectWithError: false });
      if (!resp) {
        return { ok: false, error: "Quest request returned nothing", at: Date.now() };
      }
      if (resp.status === 429) {
        return {
          ok: false,
          rateLimited: true,
          retryAfter: num(resp.body?.retry_after) ?? 5.5,
          at: Date.now(),
        };
      }
      if (resp.status >= 400) {
        return { ok: false, error: "Quest request failed: HTTP " + resp.status, at: Date.now() };
      }
      const quests = (resp.body?.quests ?? []).map((q) => {
        const task = taskOf(q);
        const reward = rewardOf(q);
        return {
          id: String(q?.id ?? ""),
          name:
            q?.config?.messages?.quest_name ??
            q?.config?.application?.name ??
            q?.id ??
            "unknown quest",
          application: q?.config?.application?.name ?? "",
          task: task.name,
          taskSupported: task.supported,
          needed: task.target,
          done: progressOf(q, task.name),
          enrolledAt: iso(q?.user_status?.enrolled_at),
          completedAt: iso(q?.user_status?.completed_at),
          claimedAt: iso(q?.user_status?.claimed_at),
          expiresAt: iso(q?.config?.expires_at),
          reward: reward.amount,
          rewardType: reward.type,
          trafficSealed: iso(q?.traffic_metadata_sealed),
        };
      });
      return { ok: true, via: found.via, at: Date.now(), quests };
    } catch (e) {
      const status = e?.status ?? e?.response?.status;
      if (status === 429) {
        return {
          ok: false,
          rateLimited: true,
          retryAfter: num(e?.body?.retry_after) ?? num(e?.response?.body?.retry_after) ?? 5.5,
          at: Date.now(),
        };
      }
      const message =
        e?.message ??
        e?.body?.message ??
        e?.response?.body?.message ??
        (status ? "Quest request failed: HTTP " + status : String(e));
      return { ok: false, error: String(message), at: Date.now() };
    }
  };

  // Discord's own claim endpoint is POST /quests/{id}/claim-reward with the
  // quest's sealed traffic metadata (see the client's QUESTS_CLAIM_REWARD).
  window.__orbFarmClaim = async (id, trafficSealed) => {
    const describe = (resp) => {
      const errors = resp?.body?.errors;
      if (Array.isArray(errors) && errors.length) {
        const first = errors[0];
        return String(first?.message ?? first?.code ?? "claim refused");
      }
      if (resp?.status >= 200 && resp?.status < 300) return null;
      return String(resp?.body?.message ?? "HTTP " + (resp?.status ?? 0));
    };
    try {
      const found = findApi();
      if (!found) return { ok: false, status: 0, error: "no api" };
      const body = {
        platform: 0,
        location: 11,
        metadata_sealed: null,
        traffic_metadata_sealed: typeof trafficSealed === "string" ? trafficSealed : null,
      };
      const resp = await found.api.post({
        url: `/quests/${id}/claim-reward`,
        body,
        rejectWithError: false,
      });
      const problem = describe(resp);
      return problem
        ? { ok: false, status: resp?.status ?? 0, error: problem }
        : { ok: true, status: resp.status };
    } catch (e) {
      const status = e?.status ?? 0;
      const message = e?.body?.message ?? e?.message ?? String(e);
      return { ok: false, status, error: String(message) };
    }
  };

  window.__orbFarmProbeVersion = 4;
})();
