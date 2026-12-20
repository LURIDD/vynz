(() => {
  const TITLE = {
    tr: "Vynz — Windows, Linux ve Android için müzik oynatıcı",
    en: "Vynz — Music player for Windows, Linux and Android",
  };
  const ok = (l) => l === "tr" || l === "en";
  const root = document.documentElement;
  let saved = null;
  try {
    saved = localStorage.getItem("vynz-lang");
  } catch {}
  const asked = new URLSearchParams(location.search).get("lang");
  const first = ok(asked)
    ? asked
    : ok(saved)
      ? saved
      : (navigator.language || "").toLowerCase().startsWith("tr")
        ? "tr"
        : "en";

  const apply = (l) => {
    root.lang = l;
    document.title = TITLE[l];
    document.querySelectorAll("[data-tr]").forEach((el) => {
      const val = el.getAttribute(`data-${l}`);
      if (val) el.setAttribute("aria-label", val);
    });
    document.querySelectorAll("[data-title-tr]").forEach((el) => {
      const val = el.getAttribute(`data-title-${l}`);
      if (val) el.setAttribute("title", val);
    });
    document.querySelectorAll("[data-set]").forEach((btn) => {
      btn.setAttribute("aria-pressed", String(btn.dataset.set === l));
    });
    window.dispatchEvent(new CustomEvent("vynz:lang", { detail: l }));
  };

  root.classList.add("js");
  apply(first);

  document.addEventListener("DOMContentLoaded", () => {
    apply(root.lang || first);
    document.querySelectorAll("[data-set]").forEach((btn) => {
      btn.addEventListener("click", () => {
        const next = btn.dataset.set;
        if (!ok(next)) return;
        apply(next);
        try {
          localStorage.setItem("vynz-lang", next);
        } catch {}
      });
    });
  });
})();
