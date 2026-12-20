const $ = (selector) => document.querySelector(selector);
const all = (selector) => document.querySelectorAll(selector);
const media = (name, ext = 'webp') => 'assets/aurora/' + name + '.' + ext;

// Keep links to the original WebGL experience and individual atlas entries working.
const chapters = [
  'spark',
  'genesis',
  'playground',
  'reality',
  'capabilities',
  'engine-proof',
  'horizon-architecture',
  'horizon-vs-nanite',
  'ignis-horizon',
  'living-landscapes',
  'plant-generation',
  'protocol',
  'roadmap',
  'root-system-panel',
  'showcase',
];
function followChapter() {
  if (chapters.includes(location.hash.slice(1)))
    location.replace('lab.html' + location.search + location.hash);
}
followChapter();
window.addEventListener('hashchange', followChapter);

let lang;
const translate = (en, pt) => (lang === 'pt' ? pt : en);
const stills = {
  wind: ['Pines above windblown grass', 'Pinheiros sobre a grama ao vento'],
  mist: ['Mist lifting over the valley', 'Névoa sobre o vale'],
  frost: ['Snow on a pine bough', 'Neve sobre um galho de pinheiro'],
  needles: ['A close look at the needles', 'Agulhas de pinheiro em detalhe'],
  snowfield: ['Snow among the grass blades', 'Neve entre as folhas de grama'],
  water: ['Puddles in the grass', 'Poças entre a grama'],
  rain: ['Rain on the hillside', 'Chuva na encosta'],
  sun: ['Sunlight through the pines', 'Luz do sol entre os pinheiros'],
  snow: ['Snowfall on the hillside', 'Neve caindo na encosta'],
};
const films = {
  aurora: [
    'Sun and wind, driving rain, then snowfall. Original score “First Light” and rain effects. No dialogue.',
    'Sol e vento, chuva forte e neve. Trilha original “First Light” e efeitos de chuva. Sem diálogo.',
  ],
  contact: [
    'Watch the grass as the player walks. Left, contact off. Right, contact on.',
    'Observe a grama durante a caminhada. À esquerda, contato desligado. À direita, contato ligado.',
  ],
};
for (const key of Object.keys(stills).slice(0, 5)) {
  const link = document.createElement('a');
  link.href = media(key);
  link.dataset.still = key;
  const img = new Image();
  img.loading = 'lazy';
  img.src = link.href;
  link.append(img);
  $('.stills').append(link);
}

const dialog = $('dialog');
const motion = $('#motion');
const hero = $('.scape video');
const reduced = matchMedia('(prefers-reduced-motion: reduce)');
let paused = reduced.matches || !!navigator.connection?.saveData;
let visible = false;
let sky = 'sun';

function syncPlayback() {
  const active = visible && !document.hidden && !dialog.open && !paused;
  const label = paused
    ? translate('Play scene', 'Reproduzir cena')
    : translate('Pause scene', 'Pausar cena');
  motion.setAttribute('aria-label', label);
  motion.title = label;
  motion.querySelector('use').setAttribute('href', paused ? '#play' : '#pause');
  if (!active) {
    hero.pause();
    return;
  }
  if (!hero.hasAttribute('src')) hero.src = media(sky, 'mp4');
  hero.play().catch((error) => {
    if (error.name === 'AbortError') return;
    paused = true;
    syncPlayback();
  });
}
hero.addEventListener('playing', () => hero.classList.add('ready'));
motion.onclick = () => {
  paused = !paused;
  syncPlayback();
};
all('[data-sky]').forEach((button) => {
  button.onclick = () => {
    if (button.dataset.sky === sky) return;
    sky = button.dataset.sky;
    all('[data-sky]').forEach((item) => item.setAttribute('aria-pressed', item === button));
    $('.scape img').src = media(sky);
    hero.classList.remove('ready');
    hero.removeAttribute('src');
    hero.load();
    syncPlayback();
  };
});
document.addEventListener('visibilitychange', syncPlayback);
reduced.addEventListener('change', () => {
  if (reduced.matches) {
    paused = true;
    syncPlayback();
  }
});
new IntersectionObserver(([entry]) => {
  visible = entry.isIntersecting;
  syncPlayback();
}).observe($('.hero'));

const detail = $('#detail');
function describe(link) {
  link.querySelector('img').alt = translate(...stills[link.dataset.still]);
}
all('details').forEach((track) => {
  track.ontoggle = () => {
    if (!track.open) return;
    detail.dataset.still = track.dataset.image;
    detail.href = media(track.dataset.image);
    detail.querySelector('img').src = detail.href;
    describe(detail);
  };
});

let selected;
function showMedia(key) {
  selected = key;
  const film = Object.hasOwn(films, key);
  $('.pager').hidden = film;
  const stage = $('#stage');
  if (film) {
    const video = document.createElement('video');
    video.controls = true;
    video.playsInline = true;
    video.className = key === 'aurora' ? 'portrait' : '';
    video.poster = media(key);
    video.src = media(key, 'mp4');
    $('#media-title').textContent = $('.tile[data-film="' + key + '"] strong').textContent;
    $('#media-info').textContent = translate(...films[key]);
    stage.replaceChildren(video);
    video.play().catch(() => {
      /* Native controls remain available. */
    });
  } else {
    const img = new Image();
    img.src = media(key);
    img.alt = translate(...stills[key]);
    $('#media-title').textContent = img.alt;
    $('#media-info').textContent =
      'Aurora dos Pinheiros · ' + translate('Ignis development build', 'Ignis em desenvolvimento');
    stage.replaceChildren(img);
  }
  if (!dialog.open) dialog.showModal();
  syncPlayback();
}
all('[data-still], [data-film]').forEach((link) => {
  link.setAttribute('aria-haspopup', 'dialog');
  link.onclick = (event) => {
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    showMedia(link.dataset.still || link.dataset.film);
  };
});
function step(delta) {
  const keys = Object.keys(stills);
  const index = keys.indexOf(selected);
  if (index >= 0) showMedia(keys[(index + delta + keys.length) % keys.length]);
}
$('#previous').onclick = () => step(-1);
$('#next').onclick = () => step(1);
dialog.onkeydown = (event) => {
  if (event.key === 'ArrowLeft') step(-1);
  if (event.key === 'ArrowRight') step(1);
};
$('#close').onclick = () => dialog.close();
dialog.onclick = (event) => {
  if (event.target === dialog) dialog.close();
};
dialog.onclose = () => {
  $('#stage video')?.pause();
  $('#stage').replaceChildren();
  syncPlayback();
};

const menu = $('.hamburger');
function toggleMenu(open) {
  menu.setAttribute('aria-expanded', open);
  $('#nav').classList.toggle('open', open);
  if (open) $('#nav a').focus({ preventScroll: true });
}
menu.onclick = () => toggleMenu(!$('#nav').classList.contains('open'));
document.addEventListener('click', (e) => {
  if (!menu.contains(e.target)) toggleMenu(false);
});
document.addEventListener('focusin', (e) => {
  if (!e.target.closest('#nav, .hamburger')) toggleMenu(false);
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && $('#nav').classList.contains('open')) {
    toggleMenu(false);
    menu.focus();
  }
});

const originalTitle = document.title;
const description = $('meta[name=description]');
const originalDescription = description.content;
const translations = Array.from(all('[data-pt]'), (node) => [node, node.textContent]);
const labels = Array.from(all('[data-label]'), (node) => [node, node.getAttribute('aria-label')]);
function setLanguage(next, persist = false) {
  lang = next;
  document.documentElement.lang = translate('en', 'pt-BR');
  document.title = translate(originalTitle, 'Ignis Engine — Crie mundos que vivem.');
  description.content = translate(
    originalDescription,
    'Engine de jogos 3D em Rust com editor nativo, simulação offline e MCP para agentes de IA. Explore a floresta e o clima da Aurora dos Pinheiros.',
  );
  for (const [node, en] of translations) node.textContent = translate(en, node.dataset.pt);
  for (const [node, en] of labels) node.setAttribute('aria-label', translate(en, node.dataset.label));
  all('[data-lang]').forEach((node) => node.setAttribute('aria-pressed', node.dataset.lang === lang));
  all('[data-local]').forEach((node) => {
    const url = new URL(node.href);
    url.searchParams.set('lang', lang);
    node.href = url.href;
  });
  all('.stills a, #detail').forEach(describe);
  syncPlayback();
  if (persist) {
    const url = new URL(location.href);
    url.searchParams.set('lang', lang);
    history.replaceState(null, '', url);
    try {
      localStorage.setItem('ignis-language', lang);
    } catch {}
  }
}
function initialLanguage() {
  let saved;
  try {
    saved = localStorage.getItem('ignis-language');
  } catch {}
  const query = new URL(location.href).searchParams.get('lang');
  return (
    [query, saved].find((value) => ['pt', 'en'].includes(value)) ??
    (navigator.language.startsWith('pt') ? 'pt' : 'en')
  );
}
all('[data-lang]').forEach((node) => (node.onclick = () => setLanguage(node.dataset.lang, true)));
setLanguage(initialLanguage());

const copy = $('#copy');
copy.setAttribute('aria-live', 'polite');
let timer;
copy.onclick = async () => {
  try {
    await navigator.clipboard.writeText($('code').textContent);
    copy.textContent = translate('Copied', 'Copiado');
  } catch {
    window.getSelection().selectAllChildren($('code'));
    copy.textContent = translate('Selected — copy manually', 'Selecionado — copie manualmente');
  }
  clearTimeout(timer);
  timer = setTimeout(() => (copy.textContent = translate('Copy', 'Copiar')), 2300);
};
