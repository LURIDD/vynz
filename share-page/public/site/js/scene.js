(() => {
  // Müzikler CC0 (OpenGameArt), kapaklar CC0 (Wikimedia Commons / Unsplash): ayrıntı site/KAYNAKLAR.txt.
  // Sözler ve kaynak etiketleri örnektir.
  const COVERS = [
    {
      id: "gece", title: "Cool City", artist: "MintoDog", src: "Spotify → YouTube Music", bpm: 124,
      img: "/site/covers/gece.webp", audio: "/site/muzik/gece.mp3", lang: "tr", style: 3.0,
      tint: [0.8, 0.5, 1.0], deep: [0.05, 0.025, 0.085],
      lyrics: [
        { o: "Gökyüzü mora çaldı, biz yola", t: "The sky turned violet, we hit the road", duet: false },
        { o: "Her yıldız bir nota, sırayla", t: "Every star a note, one by one", duet: true },
        { o: "Radyoyu aç, ufuk yaklaşsın", t: "Turn it up, let the horizon come closer", duet: false },
        { o: "Bu gece hepimize yeter", t: "There's enough of this night for us all", duet: true },
      ],
    },
    {
      id: "neon", title: "Space City", artist: "MintoDog", src: "YouTube Music", bpm: 115,
      img: "/site/covers/neon.webp", audio: "/site/muzik/neon.mp3", lang: "tr", style: 2.0,
      tint: [0.93, 0.36, 0.95], deep: [0.055, 0.02, 0.1],
      lyrics: [
        { o: "Şehir hızlandı, ışıklar çizgi oldu", t: "The city sped up, the lights turned to lines", duet: false },
        { o: "Kırmızıda bile durmuyor bu gece", t: "Tonight won't stop, not even on red", duet: false },
        { o: "Camı indir, rüzgâr nakaratı bilsin", t: "Roll the window down, let the wind learn the chorus", duet: true },
        { o: "Sabah olmadan bir tur daha", t: "One more lap before the morning", duet: false },
      ],
    },
    {
      id: "sahne", title: "Slampe", artist: "Fupi", src: "SoundCloud", bpm: 114,
      img: "/site/covers/sahne.webp", audio: "/site/muzik/sahne.mp3", lang: "tr", style: 0.0,
      tint: [0.7, 0.42, 1.0], deep: [0.04, 0.02, 0.1],
      lyrics: [
        { o: "Bin kişi aynı anda nefes aldı", t: "A thousand people took the same breath", duet: false },
        { o: "Bas vurunca yer yerinden oynadı", t: "The bass dropped and the floor came loose", duet: true },
        { o: "Eller havada, saat umurumda değil", t: "Hands in the air, I don't care what time it is", duet: false },
        { o: "Son şarkı deme, daha yeni başladık", t: "Don't say last song, we've only just begun", duet: true },
      ],
    },
    {
      id: "duman", title: "Funky Disco Beats", artist: "Fupi", src: "YouTube Music", bpm: 110,
      img: "/site/covers/duman.webp", audio: "/site/muzik/duman.mp3", lang: "tr", style: 1.0,
      tint: [1.0, 0.45, 0.68], deep: [0.1, 0.025, 0.07],
      lyrics: [
        { o: "Pembe duman, parlak bir pist", t: "Pink smoke, a shining floor", duet: false },
        { o: "Ayakkabılar benden önce dans ediyor", t: "My shoes are dancing ahead of me", duet: false },
        { o: "Sen dön, ben ritmi tutarım", t: "You spin, I'll hold the beat", duet: true },
        { o: "Kimse oturmuyor bu şarkıda", t: "Nobody sits this one out", duet: false },
      ],
    },
  ];

  // Bir söz satırı sekiz vuruş sürer
  const lineSec = () => (8 * 60) / COVERS[activeIdx].bpm;
  const $ = (s) => document.querySelector(s);
  const $$ = (s) => document.querySelectorAll(s);
  const root = document.documentElement;
  const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

  let activeIdx = 0;
  let prevIdx = 0;
  let mixProgress = 1;
  let isPlaying = !reducedMotion.matches;
  let songClock = 0.6;
  let shownLine = -1;
  let selectedQuoteLine = 0;
  let lyricWordSpans = [];
  let queueButtons = [];

  let scrollNorm = 0;
  let smoothScroll = 0;
  let pointerX = 0.5;
  let pointerY = 0.5;
  let smoothPX = 0.5;
  let smoothPY = 0.5;

  // İşletim sistemine göre birincil indirme etiketi
  const ua = navigator.userAgent || "";
  if (/Windows/i.test(ua)) {
    const gen = $("#dl-generic");
    const win = $("#dl-win");
    if (gen && win) {
      gen.hidden = true;
      win.hidden = false;
    }
  } else if (/Linux/i.test(ua) && !/Android/i.test(ua)) {
    const gen = $("#dl-generic");
    const lin = $("#dl-linux");
    if (gen && lin) {
      gen.hidden = true;
      lin.hidden = false;
    }
  }

  // Birleşik sıra listesini oluştur
  const queueContainer = $("#queue-list");
  if (queueContainer) {
    queueButtons = COVERS.map((c, idx) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "q-track";
      btn.setAttribute("aria-pressed", String(idx === 0));

      const img = document.createElement("img");
      img.src = c.img;
      img.alt = "";
      img.width = 38;
      img.height = 38;

      const meta = document.createElement("span");
      const title = document.createElement("span");
      title.className = "q-title";
      title.textContent = c.title;
      const artist = document.createElement("span");
      artist.className = "q-artist";
      artist.textContent = c.artist;
      meta.append(title, artist);

      const src = document.createElement("span");
      src.className = "q-src";
      src.textContent = c.src;

      btn.append(img, meta, src);
      btn.addEventListener("click", () => selectCover(idx));
      queueContainer.append(btn);
      return btn;
    });
  }

  const lyricsStream = $("#lyrics-stream");
  const lyricsLinesEl = $("#lyrics-lines");
  if (lyricsStream) {
    lyricsStream.classList.add("duet-on");
  }

  function renderLyricsDOM(cover) {
    if (!lyricsLinesEl) return;
    lyricWordSpans = [];
    const nodes = cover.lyrics.map((item, lineIdx) => {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "ly-btn" + (item.duet ? " is-duet" : "");
      btn.lang = cover.lang;

      const orig = document.createElement("span");
      orig.className = "ly-orig";
      const words = item.o.split(" ").map((w, wIdx) => {
        const ws = document.createElement("span");
        ws.className = "ly-word";
        ws.textContent = w;
        if (wIdx > 0) orig.append(" ");
        orig.append(ws);
        return ws;
      });
      lyricWordSpans.push(words);

      const sub = document.createElement("span");
      sub.className = "ly-sub";
      sub.lang = "en";
      sub.textContent = item.t;

      btn.append(orig, sub);
      btn.addEventListener("click", () => {
        selectedQuoteLine = lineIdx;
        seekTo(lineIdx * lineSec() + 0.02);
        shownLine = -1;
        updateLyricsProgress();
        const qcLine = $("#qc-line");
        if (qcLine) qcLine.textContent = item.o;
      });
      return btn;
    });
    lyricsLinesEl.replaceChildren(...nodes);
  }

  function updateLyricsProgress() {
    const cover = COVERS[activeIdx];
    const totalLines = cover.lyrics.length;
    const lineIdx = Math.floor(songClock / lineSec()) % totalLines;
    const lineFrac = reducedMotion.matches ? 1 : Math.min(1, (songClock % lineSec()) / (lineSec() * 0.78));

    if (lineIdx !== shownLine) {
      shownLine = lineIdx;
      if (lyricsLinesEl) {
        Array.from(lyricsLinesEl.children).forEach((el, i) => {
          const active = i === lineIdx;
          el.classList.toggle("is-active", active);
          if (active) el.setAttribute("aria-current", "true");
          else el.removeAttribute("aria-current");
        });
      }
      const nextIdx = (lineIdx + 1) % totalLines;
      const nowEl = $("#mini-line-now");
      const trEl = $("#mini-line-tr");
      const nextEl = $("#mini-line-next");
      if (nowEl) nowEl.textContent = cover.lyrics[lineIdx].o;
      if (trEl) trEl.textContent = cover.lyrics[lineIdx].t;
      if (nextEl) nextEl.textContent = cover.lyrics[nextIdx].o;

      const qcLine = $("#qc-line");
      if (qcLine && selectedQuoteLine === null) {
        qcLine.textContent = cover.lyrics[lineIdx].o;
      }
    }

    lyricWordSpans.forEach((words, idx) => {
      if (idx !== lineIdx) {
        words.forEach((w) => w.classList.remove("is-lit"));
        return;
      }
      const litCount = Math.ceil(lineFrac * words.length);
      words.forEach((w, wIdx) => {
        w.classList.toggle("is-lit", wIdx < litCount);
      });
    });

    const miniFill = $("#mini-fill");
    if (miniFill) {
      const cycle = (songClock % (lineSec() * totalLines)) / (lineSec() * totalLines);
      miniFill.style.transform = `scaleX(${(0.15 + cycle * 0.85).toFixed(3)})`;
    }
  }

  // MÜZİK: %2 düzeyde, sayfa açılır açılmaz çalmayı dener. Tarayıcı engellerse ilk tıklama ya da tuşta başlar.
  // Ziyaretçi susturursa tercih hatırlanır.
  const MUSIC_LEVEL = 0.02;
  let audioCtx = null;
  let gainNode = null;
  let analyser = null;
  let bins = null;
  let player = null;
  let loadedIdx = -1;
  let loadSeq = 0;
  let musicOn = true;
  let unlocked = false;
  let beat = 0;
  let bassAvg = 0;
  const blobs = new Map();
  try {
    musicOn = localStorage.getItem("vynz-music") !== "off";
  } catch {}

  const btnAudio = $("#btn-audio");
  const musicPlaying = () => Boolean(player && loadedIdx === activeIdx && !player.paused);

  function showAudioState() {
    const on = musicPlaying();
    if (btnAudio) btnAudio.setAttribute("aria-pressed", String(on));
    const icon = $("#audio-icon");
    if (icon) icon.setAttribute("href", on ? "#i-sound-on" : "#i-sound-off");
  }

  // Başlangıç değeri her seferinde açıkça yazılır: Firefox iptal edilen geçişten sonra tam sesten
  // başlıyordu. Düzey hiçbir koşulda MUSIC_LEVEL'ı aşmaz.
  function fade(to, sec) {
    if (!gainNode) return;
    const g = gainNode.gain;
    const now = audioCtx.currentTime;
    const from = Math.max(0, Math.min(g.value, MUSIC_LEVEL));
    g.cancelScheduledValues(0);
    g.setValueAtTime(from, now);
    g.linearRampToValueAtTime(Math.min(to, MUSIC_LEVEL), now + sec);
  }

  function buildAudio() {
    const AC = window.AudioContext || window.webkitAudioContext;
    if (player || !AC) return Boolean(player);
    player = new Audio();
    player.loop = true;
    audioCtx = new AC();
    analyser = audioCtx.createAnalyser();
    analyser.fftSize = 1024;
    analyser.smoothingTimeConstant = 0.5;
    bins = new Uint8Array(analyser.frequencyBinCount);
    gainNode = audioCtx.createGain();
    gainNode.gain.setValueAtTime(0, 0);
    audioCtx.createMediaElementSource(player).connect(analyser);
    analyser.connect(gainNode);
    gainNode.connect(audioCtx.destination);
    player.addEventListener("play", showAudioState);
    player.addEventListener("pause", showAudioState);
    return true;
  }

  // Parça bellekten çalınır: satıra tıklayınca atlama her sunucuda çalışır.
  async function trackUrl(idx) {
    if (!blobs.has(idx)) {
      const res = await fetch(COVERS[idx].audio);
      if (!res.ok) throw new Error("müzik " + res.status);
      blobs.set(idx, URL.createObjectURL(await res.blob()));
    }
    return blobs.get(idx);
  }

  // Yalnız kullanıcı hareketinden sonra ya da tarayıcı izin verdiğinde çağrılır.
  async function syncMusic() {
    const want = musicOn && unlocked && !document.hidden && (isPlaying || reducedMotion.matches);
    const seq = ++loadSeq;
    if (!want) {
      if (player && !player.paused) {
        fade(0, 0.3);
        window.setTimeout(() => {
          if (seq === loadSeq) player.pause();
        }, 320);
      }
      return;
    }
    if (!buildAudio()) return;
    audioCtx.resume();
    try {
      if (loadedIdx !== activeIdx) {
        const idx = activeIdx;
        fade(0, 0.25);
        const url = await trackUrl(idx);
        if (seq !== loadSeq) return;
        player.src = url;
        loadedIdx = idx;
        songClock = 0;
      }
      await player.play();
      if (audioCtx.state !== "running") {
        await Promise.race([audioCtx.resume(), new Promise((ok) => window.setTimeout(ok, 400))]);
        if (audioCtx.state !== "running") {
          player.pause();
          throw new DOMException("ses engelli", "NotAllowedError");
        }
      }
      if (seq === loadSeq) fade(MUSIC_LEVEL, 0.9);
    } catch (err) {
      if (err && err.name === "NotAllowedError") unlocked = false;
      showAudioState();
    }
  }

  function seekTo(sec) {
    songClock = sec;
    if (musicPlaying()) player.currentTime = sec;
  }

  // Bas vuruşu 0–1; sahne ışığı ve kapak buna tepki verir.
  function readBeat(dt) {
    let hit = 0;
    if (musicPlaying()) {
      analyser.getByteFrequencyData(bins);
      let sum = 0;
      for (let i = 1; i <= 4; i++) sum += bins[i];
      const bass = sum / (4 * 255);
      bassAvg += (bass - bassAvg) * Math.min(1, dt * 1.6);
      hit = Math.max(0, Math.min(1, (bass - bassAvg) * 5));
    }
    beat = hit > beat ? beat + (hit - beat) * Math.min(1, dt * 22) : Math.max(0, beat - dt * 2.4);
  }

  function setMusic(on) {
    musicOn = on;
    try {
      localStorage.setItem("vynz-music", on ? "on" : "off");
    } catch {}
    if (on) {
      unlocked = true;
      if (!isPlaying && !reducedMotion.matches) setPlaying(true);
    }
    syncMusic();
  }

  if (btnAudio) btnAudio.addEventListener("click", () => setMusic(!musicPlaying()));

  // Açılışta engellenirse: tarayıcının izin verdiği ilk harekette başlar, başlayana dek dinler.
  function firstGesture(e) {
    if (unlocked || !musicOn || reducedMotion.matches) return;
    if (e.type === "keydown" && ["Escape", "Tab", "Shift", "Control", "Alt", "Meta"].includes(e.key)) return;
    // Müzik düğmesi kendi işini yapar; siteden çıkan bağlantı müzik başlatmasın.
    const t = e.target instanceof Element ? e.target : null;
    if (t && t.closest("#btn-audio, a[href^='http']")) return;
    unlocked = true;
    syncMusic();
  }
  ["pointerdown", "click", "keydown"].forEach((ev) => window.addEventListener(ev, firstGesture));

  function tryAutoplay() {
    if (!musicOn || reducedMotion.matches) return;
    unlocked = true;
    syncMusic();
  }

  // KAPAK SEÇİMİ
  function selectCover(idx, immediate = false) {
    const next = (idx + COVERS.length) % COVERS.length;
    if (next === activeIdx && !immediate) return;
    prevIdx = activeIdx;
    activeIdx = next;
    mixProgress = immediate || reducedMotion.matches ? 1 : 0;

    const c = COVERS[activeIdx];
    root.setAttribute("data-cover", c.id);

    const imgs = ["#hero-cover-img", "#fallback-img", "#qc-img", "#mini-img", "#deck-img"];
    imgs.forEach((sel) => {
      const el = $(sel);
      if (el) el.src = c.img;
    });

    $$("[data-active-title]").forEach((el) => {
      el.textContent = c.title;
    });
    $$("[data-active-artist]").forEach((el) => {
      el.textContent = c.artist;
    });
    $$("[data-active-src]").forEach((el) => {
      el.textContent = c.src;
    });

    $$("[data-pick]").forEach((btn) => {
      btn.setAttribute("aria-pressed", String(Number(btn.dataset.pick) === activeIdx));
    });
    queueButtons.forEach((btn, i) => {
      btn.setAttribute("aria-pressed", String(i === activeIdx));
    });

    selectedQuoteLine = 0;
    const qcLine = $("#qc-line");
    if (qcLine) qcLine.textContent = c.lyrics[0].o;

    songClock = 0.02;
    shownLine = -1;
    renderLyricsDOM(c);
    updateLyricsProgress();

    syncMusic();
    scheduleRender();
  }

  $$("[data-pick]").forEach((btn) => {
    btn.addEventListener("click", () => selectCover(Number(btn.dataset.pick)));
  });

  // OYNAT / DURAKLAT VE ETKİLEŞİMLİ DÜĞMELER
  function setPlaying(val) {
    isPlaying = val;
    $$("[data-play-icon]").forEach((u) => {
      u.setAttribute("href", isPlaying ? "#i-pause" : "#i-play");
    });
    syncMusic();
    scheduleRender();
  }

  $$("[data-act-play]").forEach((btn) => {
    btn.addEventListener("click", () => setPlaying(!isPlaying));
  });

  const btnTrans = $("#btn-trans");
  if (btnTrans && lyricsStream) {
    btnTrans.addEventListener("click", () => {
      const on = btnTrans.getAttribute("aria-pressed") !== "true";
      btnTrans.setAttribute("aria-pressed", String(on));
      lyricsStream.classList.toggle("hide-trans", !on);
    });
  }

  const btnDuet = $("#btn-duet");
  if (btnDuet && lyricsStream) {
    btnDuet.addEventListener("click", () => {
      const on = btnDuet.getAttribute("aria-pressed") !== "true";
      btnDuet.setAttribute("aria-pressed", String(on));
      lyricsStream.classList.toggle("duet-on", on);
    });
  }

  const btnMiniMic = $("#btn-mini-mic");
  const miniWindow = $("#mini-window");
  if (btnMiniMic && miniWindow) {
    btnMiniMic.addEventListener("click", () => {
      const open = btnMiniMic.getAttribute("aria-pressed") !== "true";
      btnMiniMic.setAttribute("aria-pressed", String(open));
      miniWindow.setAttribute("data-lyrics-open", String(open));
    });
  }

  // Linux kurulum komutu kopyalama
  const btnCopy = $("#btn-copy-cmd");
  const cmdEl = $("#linux-cmd");
  if (btnCopy && cmdEl) {
    btnCopy.addEventListener("click", async () => {
      const text = cmdEl.textContent.trim();
      let copied = false;
      try {
        if (navigator.clipboard && navigator.clipboard.writeText) {
          await navigator.clipboard.writeText(text);
          copied = true;
        }
      } catch {}
      if (!copied) {
        const ta = document.createElement("textarea");
        ta.value = text;
        ta.setAttribute("readonly", "");
        document.body.append(ta);
        ta.select();
        try {
          document.execCommand("copy");
          copied = true;
        } catch {}
        ta.remove();
      }
      if (copied) {
        const icon = $("#copy-icon");
        if (icon) icon.setAttribute("href", "#i-check");
        window.setTimeout(() => {
          if (icon) icon.setAttribute("href", "#i-copy");
        }, 1600);
      }
    });
  }

  // KAYDIRMA DERİNLİĞİ VE DURAK İZLEYİCİ
  const railLinks = Array.from($$(".depth-rail a"));
  const sections = Array.from($$("main .act"));
  const heroSleeve = $("#hero-sleeve");

  function updateScrollMetrics() {
    const maxScroll = Math.max(1, document.documentElement.scrollHeight - window.innerHeight);
    scrollNorm = Math.max(0, Math.min(1, window.scrollY / maxScroll));

    if (heroSleeve && !reducedMotion.matches) {
      const plunge = Math.min(1, window.scrollY / Math.max(360, window.innerHeight * 0.72));
      const scale = 1 + plunge * 0.24;
      const op = Math.max(0.08, 1 - plunge * 0.92);
      heroSleeve.style.transform = `scale(${scale.toFixed(3)})`;
      heroSleeve.style.opacity = op.toFixed(3);
    } else if (heroSleeve) {
      heroSleeve.style.transform = "none";
      heroSleeve.style.opacity = "1";
    }

    const mid = window.scrollY + window.innerHeight * 0.45;
    let currentIdx = 0;
    sections.forEach((sec, idx) => {
      if (sec.offsetTop <= mid) currentIdx = idx;
    });
    railLinks.forEach((a, idx) => {
      if (idx === currentIdx) a.setAttribute("aria-current", "true");
      else a.removeAttribute("aria-current");
    });
  }

  window.addEventListener("scroll", () => {
    updateScrollMetrics();
    scheduleRender();
  }, { passive: true });

  window.addEventListener("pointermove", (e) => {
    if (reducedMotion.matches) return;
    pointerX = e.clientX / Math.max(1, window.innerWidth);
    pointerY = 1.0 - e.clientY / Math.max(1, window.innerHeight);
  }, { passive: true });

  // TEK GEÇİŞLİ WEBGL SAHNESİ ("Kapağın İçine Gir")
  const canvas = $("#gl-stage");
  let gl = null;
  if (canvas) {
    try {
      gl = canvas.getContext("webgl", {
        alpha: false,
        antialias: false,
        depth: false,
        stencil: false,
        powerPreference: "high-performance",
        preserveDrawingBuffer: false,
      });
    } catch {}
  }

  const VERT_SRC = `
    attribute vec2 aPos;
    varying vec2 vUv;
    void main() {
      vUv = aPos * 0.5 + 0.5;
      gl_Position = vec4(aPos, 0.0, 1.0);
    }
  `;

  const FRAG_SRC = `
    precision mediump float;
    varying vec2 vUv;
    uniform sampler2D uTexA;
    uniform sampler2D uTexB;
    uniform float uMix;
    uniform float uTime;
    uniform float uScroll;
    uniform vec2 uRes;
    uniform vec2 uPointer;
    uniform float uStyleA;
    uniform float uStyleB;
    uniform vec3 uTint;
    uniform vec3 uDeep;
    uniform float uBeat;

    float hash(vec2 p) {
      return fract(sin(dot(p, vec2(127.1, 311.7))) * 43758.5453123);
    }

    vec2 styleWarp(vec2 p, float t, float st) {
      if (st < 0.5) {
        // Deniz dalgası ve bakır yakamoz kırılması
        float w1 = sin(p.y * 8.5 + t * 0.75) * 0.028;
        float w2 = cos(p.x * 6.0 - t * 0.52 + p.y * 3.0) * 0.022;
        return vec2(w1 + w2, sin(p.x * 5.2 + t * 0.6) * 0.024);
      } else if (st < 1.5) {
        // Zeytin dalı gölgesi ve organik rüzgâr kıvrımı
        float sw = sin(p.x * 4.4 + p.y * 5.2 + t * 0.48);
        float cw = cos(p.y * 6.8 - t * 0.38);
        return vec2(sw * 0.03, cw * 0.028);
      } else if (st < 2.5) {
        // Prizmatik cam kırılması
        float diag = p.x * 5.5 - p.y * 5.5;
        float facet = sin(diag + t * 0.65) * 0.034;
        return vec2(facet, -facet * 0.82 + sin(p.x * 4.0 + t * 0.4) * 0.016);
      } else {
        // Yağmur halkası kırılması
        vec2 c = p - vec2(0.56, 0.48);
        float r = length(c) + 0.001;
        float rip = sin(r * 22.0 - t * 1.35) * exp(-r * 2.2) * 0.032;
        return (c / r) * rip;
      }
    }

    void main() {
      vec2 uv = vUv;
      float aspect = uRes.x / max(1.0, uRes.y);
      vec2 p = (uv - 0.5) * vec2(aspect, 1.0);

      // Kapağın yüzeyinden içeri girme (portal plunge)
      float plunge = smoothstep(0.0, 0.36, uScroll);
      vec2 centerOffset = mix(vec2(0.22 * min(aspect, 1.4), 0.02), vec2(0.0, 0.0), plunge);
      vec2 parallax = (uPointer - 0.5) * 0.055 * (1.0 - 0.4 * plunge);
      vec2 q = p - centerOffset - parallax;

      float zoom = mix(1.28, 0.62, plunge) * (1.0 - 0.14 * sin(uScroll * 3.14159)) * (1.0 - 0.035 * uBeat);
      vec2 baseUv = q * zoom + 0.5;

      // Sıvı kapak akışı ve kırılma
      vec2 warpA = styleWarp(baseUv, uTime, uStyleA);
      vec2 warpB = styleWarp(baseUv, uTime, uStyleB);
      vec2 flow = mix(warpA, warpB, uMix);

      // Durak 02 (Üç kaynağın birleşmesi): üç ışık akıntısı merkezde buluşur
      float actStream = exp(-pow((uScroll - 0.24) * 6.5, 2.0));
      float ribbon = sin(uv.y * 10.0 - uTime * 0.9 + uv.x * 3.5) * 0.035 * actStream;

      // Durak 03 (Sıvı kapak sözleri): geniş ipeksi dalga
      float actLyrics = exp(-pow((uScroll - 0.46) * 5.2, 2.0));
      vec2 silk = vec2(
        sin(uv.y * 4.2 + uTime * 0.55),
        cos(uv.x * 3.8 - uTime * 0.45)
      ) * 0.055 * actLyrics;

      vec2 sampleUv = clamp(baseUv + flow * (0.75 + 1.15 * plunge) + vec2(ribbon, 0.0) + silk, 0.02, 0.98);

      // Sıcak mercek kırılması (renk saçılması olmadan yumuşak cam kırılması)
      vec2 refractShift = flow * 0.11;
      vec3 colA;
      colA.r = texture2D(uTexA, clamp(sampleUv + refractShift, 0.01, 0.99)).r;
      colA.g = texture2D(uTexA, clamp(sampleUv + refractShift * 0.35, 0.01, 0.99)).g;
      colA.b = texture2D(uTexA, sampleUv).b;

      vec3 colB;
      colB.r = texture2D(uTexB, clamp(sampleUv + refractShift, 0.01, 0.99)).r;
      colB.g = texture2D(uTexB, clamp(sampleUv + refractShift * 0.35, 0.01, 0.99)).g;
      colB.b = texture2D(uTexB, sampleUv).b;

      vec3 texCol = mix(colA, colB, uMix);

      // Kapağın dış eşiği ve içeri girince açılan ışık diyaframı
      vec2 boxD = abs(q) - vec2(mix(0.34, 1.65, plunge));
      float frameDist = length(max(boxD, 0.0)) + min(max(boxD.x, boxD.y), 0.0);
      float rimGlow = exp(-abs(frameDist) * 14.0) * (1.0 - plunge * 0.72);
      float insideMask = smoothstep(0.45, -0.18, frameDist);

      // Kostik ışık parıltısı
      float caustic = sin((sampleUv.x + sampleUv.y) * 14.0 + uTime * 0.7) *
                      cos((sampleUv.x - sampleUv.y) * 11.0 - uTime * 0.55);
      caustic = smoothstep(0.15, 0.95, caustic) * 0.16;

      // Durak 05 (Masaüstü - Telefon eşitleme köprüsü)
      float actSync = exp(-pow((uScroll - 0.78) * 6.5, 2.0));
      float d1 = length(p - vec2(-0.28, 0.0));
      float d2 = length(p - vec2(0.28, 0.0));
      float syncGlow = (exp(-d1 * 4.2) + exp(-d2 * 4.2)) * 0.22 * actSync;

      // Karanlık oda atmosfer birleşimi
      // Koyu kapaklar da sahneyi doldursun: orta tonlar açılır
      vec3 ambient = mix(uDeep, pow(texCol, vec3(0.72)), 0.46 + 0.42 * insideMask);
      ambient += uTint * (rimGlow * 0.38 + caustic * (0.4 + 0.6 * plunge) + syncGlow);

      // Vuruşta kapağın kendi rengi parlar
      ambient += (texCol * 0.3 + uTint * 0.07) * uBeat * (0.45 + 0.55 * insideMask);

      // Kurulum durağında dinginleşme (okunaklılığı artırır)
      float calmEnd = smoothstep(0.82, 0.98, uScroll);
      ambient = mix(ambient, mix(uDeep, texCol * 0.45, 0.35), calmEnd * 0.55);

      // Parlak çizgiler yazının arkasında kalınca okunurluk düşmesin: renk kalır, parlaklığın tavanı olur
      float lum = dot(ambient, vec3(0.2126, 0.7152, 0.0722));
      float cap = 0.37 + 0.08 * uBeat;
      float knee = lum < cap * 0.5 ? lum : cap * 0.5 + cap * 0.5 * (1.0 - exp(-(lum - cap * 0.5) / (cap * 0.5)));
      ambient *= knee / max(lum, 0.001);
      ambient = max(vec3(0.0), mix(vec3(knee), ambient, 1.3));

      // Metin tarafını koruyan yumuşak karanlık oda gölgesi
      float vignette = smoothstep(1.42, 0.28, length(p * vec2(0.82, 1.05)));
      ambient *= mix(0.46, 1.04, vignette);

      // 35mm analog film greni
      vec2 gp = floor(uv * uRes);
      float grain = (hash(gp + vec2(fract(uTime * 0.37) * 173.0, fract(uTime * 0.61) * 91.0)) - 0.5) * 0.026;
      vec3 finalCol = clamp(ambient + grain, 0.0, 1.0);

      gl_FragColor = vec4(finalCol, 1.0);
    }
  `;

  let program = null;
  let uniforms = {};
  const textures = new Array(COVERS.length).fill(null);
  let renderScale = 0.85;
  let rafId = 0;
  let lastNow = 0;
  let shaderClock = 1.5;
  let frameSamples = [];

  function compileShader(type, src) {
    const sh = gl.createShader(type);
    gl.shaderSource(sh, src);
    gl.compileShader(sh);
    if (!gl.getShaderParameter(sh, gl.COMPILE_STATUS)) {
      gl.deleteShader(sh);
      return null;
    }
    return sh;
  }

  function createFallbackTexture(rgb) {
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, tex);
    const px = new Uint8Array([
      Math.round(rgb[0] * 255),
      Math.round(rgb[1] * 255),
      Math.round(rgb[2] * 255),
      255,
    ]);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 1, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, px);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    return tex;
  }

  function loadCoverTexture(idx) {
    const cover = COVERS[idx];
    textures[idx] = createFallbackTexture(cover.tint);
    const img = new Image();
    img.decoding = "async";
    img.onload = () => {
      if (!gl) return;
      const tex = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, tex);
      gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, img);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
      textures[idx] = tex;
      scheduleRender();
    };
    img.src = cover.img;
  }

  function resizeCanvas() {
    if (!gl || !canvas) return;
    const dpr = Math.min(window.devicePixelRatio || 1, 1.5) * renderScale;
    const w = Math.max(2, Math.floor(window.innerWidth * dpr));
    const h = Math.max(2, Math.floor(window.innerHeight * dpr));
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
      gl.viewport(0, 0, w, h);
    }
  }

  function initWebGL() {
    if (!gl) return false;
    const vs = compileShader(gl.VERTEX_SHADER, VERT_SRC);
    const fs = compileShader(gl.FRAGMENT_SHADER, FRAG_SRC);
    if (!vs || !fs) {
      gl = null;
      return false;
    }
    program = gl.createProgram();
    gl.attachShader(program, vs);
    gl.attachShader(program, fs);
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      gl = null;
      return false;
    }
    gl.useProgram(program);

    const buf = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, buf);
    gl.bufferData(
      gl.ARRAY_BUFFER,
      new Float32Array([-1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1]),
      gl.STATIC_DRAW
    );
    const aPos = gl.getAttribLocation(program, "aPos");
    gl.enableVertexAttribArray(aPos);
    gl.vertexAttribPointer(aPos, 2, gl.FLOAT, false, 0, 0);

    [
      "uTexA", "uTexB", "uMix", "uTime", "uScroll",
      "uRes", "uPointer", "uStyleA", "uStyleB", "uTint", "uDeep", "uBeat",
    ].forEach((name) => {
      uniforms[name] = gl.getUniformLocation(program, name);
    });

    COVERS.forEach((_, idx) => loadCoverTexture(idx));
    resizeCanvas();
    root.classList.add("webgl-ready");
    return true;
  }

  function drawGLFrame() {
    if (!gl || !program) return;
    gl.useProgram(program);

    const covA = COVERS[prevIdx];
    const covB = COVERS[activeIdx];
    const m = mixProgress;

    const tint = [
      covA.tint[0] + (covB.tint[0] - covA.tint[0]) * m,
      covA.tint[1] + (covB.tint[1] - covA.tint[1]) * m,
      covA.tint[2] + (covB.tint[2] - covA.tint[2]) * m,
    ];
    const deep = [
      covA.deep[0] + (covB.deep[0] - covA.deep[0]) * m,
      covA.deep[1] + (covB.deep[1] - covA.deep[1]) * m,
      covA.deep[2] + (covB.deep[2] - covA.deep[2]) * m,
    ];

    gl.activeTexture(gl.TEXTURE0);
    gl.bindTexture(gl.TEXTURE_2D, textures[prevIdx]);
    gl.uniform1i(uniforms.uTexA, 0);

    gl.activeTexture(gl.TEXTURE1);
    gl.bindTexture(gl.TEXTURE_2D, textures[activeIdx]);
    gl.uniform1i(uniforms.uTexB, 1);

    gl.uniform1f(uniforms.uMix, m);
    gl.uniform1f(uniforms.uTime, shaderClock);
    gl.uniform1f(uniforms.uScroll, smoothScroll);
    gl.uniform2f(uniforms.uRes, canvas.width, canvas.height);
    gl.uniform2f(uniforms.uPointer, smoothPX, smoothPY);
    gl.uniform1f(uniforms.uStyleA, covA.style);
    gl.uniform1f(uniforms.uStyleB, covB.style);
    gl.uniform3fv(uniforms.uTint, tint);
    gl.uniform3fv(uniforms.uDeep, deep);
    gl.uniform1f(uniforms.uBeat, beat);

    gl.drawArrays(gl.TRIANGLES, 0, 6);
  }

  function shouldAnimateContinuously() {
    if (document.hidden) return false;
    if (reducedMotion.matches) return false;
    if (isPlaying) return true;
    if (mixProgress < 0.999) return true;
    if (Math.abs(scrollNorm - smoothScroll) > 0.0015) return true;
    return false;
  }

  function tick(now) {
    rafId = 0;
    const rawDt = lastNow ? (now - lastNow) / 1000 : 0.016;
    lastNow = now;
    const dt = Math.min(0.1, Math.max(0.001, rawDt));

    // Zayıf ekran kartında otomatik çözünürlük düşürme (60 kare hedefi)
    if (gl && isPlaying && rawDt < 0.25 && renderScale > 0.5) {
      frameSamples.push(rawDt * 1000);
      if (frameSamples.length >= 24) {
        const avgMs = frameSamples.reduce((a, b) => a + b, 0) / frameSamples.length;
        frameSamples.length = 0;
        if (avgMs > 21.5) {
          renderScale = Math.max(0.5, renderScale - 0.16);
          resizeCanvas();
        }
      }
    }

    if (reducedMotion.matches) {
      smoothScroll = scrollNorm;
      mixProgress = 1;
    } else {
      smoothScroll += (scrollNorm - smoothScroll) * Math.min(1, dt * 8.5);
      smoothPX += (pointerX - smoothPX) * Math.min(1, dt * 5.0);
      smoothPY += (pointerY - smoothPY) * Math.min(1, dt * 5.0);
      if (mixProgress < 1) {
        mixProgress = Math.min(1, mixProgress + dt * 1.35);
      }
      if (isPlaying) {
        shaderClock += dt;
        songClock = musicPlaying() ? player.currentTime : songClock + dt;
        updateLyricsProgress();
      }
    }

    readBeat(dt);
    root.style.setProperty("--beat", beat.toFixed(3));
    drawGLFrame();

    if (shouldAnimateContinuously()) {
      rafId = window.requestAnimationFrame(tick);
    } else {
      lastNow = 0;
    }
  }

  function scheduleRender() {
    if (document.hidden) return;
    if (!rafId) {
      rafId = window.requestAnimationFrame(tick);
    }
  }

  window.addEventListener("resize", () => {
    resizeCanvas();
    updateScrollMetrics();
    scheduleRender();
  });

  document.addEventListener("visibilitychange", () => {
    syncMusic();
    if (document.hidden) {
      if (rafId) {
        window.cancelAnimationFrame(rafId);
        rafId = 0;
      }
      lastNow = 0;
    } else {
      scheduleRender();
    }
  });

  reducedMotion.addEventListener("change", () => {
    if (reducedMotion.matches) {
      setPlaying(false);
    }
    updateScrollMetrics();
    updateLyricsProgress();
    scheduleRender();
  });

  // Başlangıç
  initWebGL();
  selectCover(0, true);
  updateScrollMetrics();
  setPlaying(!reducedMotion.matches);
  tryAutoplay();
  scheduleRender();
})();
