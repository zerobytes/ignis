import { frames } from './assets/aurora/systems/readings.js';

import { library } from './library.js';

const docs = 'https://github.com/zerobytes/ignis/blob/main/docs/';
const studies = {
  thaw: {
    label: ['Snowmelt', 'Degelo'],
    system: ['Snow · Earthwork', 'Neve · Earthwork'],
    title: ['From snow to standing water', 'Da neve à poça'],
    story: [
      'Watch snow cover the grass from the base up. At −8 °C, snow builds up on the ground and in the crowns. We stop the snowfall and raise the air to 29 °C. Meltwater fills the soil film, then spills into Earthwork. Every drop in these pools came from snow.',
      'A neve cobre a grama de baixo para cima. A −8 °C, a neve se acumula no chão e nas copas. Interrompemos a nevada e subimos a temperatura para 29 °C. O degelo enche a película de água no solo. O excedente vai para o Earthwork. Toda a água dessas poças veio da neve.',
    ],
    labels: [
      ['Local air', 'Ar local', '°C'],
      ['Snow at player', 'Neve junto ao jogador', 'cm'],
      ['Water in 24 × 24 m', 'Água em 24 × 24 m', 'L'],
    ],
    phases: [
      [0, 'Dry ground', 'Solo seco'],
      [14, 'Snowfall', 'Neve'],
      [49, 'Snowpack', 'Acúmulo'],
      [61, 'Thaw', 'Degelo'],
      [82, 'Pools', 'Poças'],
    ],
    path: 'weather.md#snow-on-planetary-surfaces',
  },
  rain: {
    label: ['Rain & runoff', 'Chuva e água'],
    system: ['Earthwork · Shallow water', 'Earthwork · Água rasa'],
    title: ['Follow the runoff', 'O caminho da água'],
    story: [
      'Grass darkens before puddles appear. On this 32 × 32 grid the first millimetre stays put. Differences in water level drive the rest between cells and out of the patch. When the rain stops, we accelerate evaporation. Watch the reflections vanish while the blades are still wet.',
      'A grama escurece antes de surgirem poças. Na grade de 32 × 32 células, o primeiro milímetro fica retido. Diferenças de nível fazem o excedente escoar entre células e sair pelas bordas. Quando a chuva para, aceleramos a evaporação. Os reflexos desaparecem com a grama ainda molhada.',
    ],
    labels: [
      ['Grass saturation', 'Saturação da grama', '%'],
      ['Water in 24 × 24 m', 'Água em 24 × 24 m', 'L'],
      ['Local flow speed', 'Escoamento local', 'm/s'],
    ],
    phases: [
      [0, 'Dry', 'Seco'],
      [12, 'Wet blades', 'Grama molhada'],
      [41, 'Runoff', 'Escoamento'],
      [55, 'Rain stops', 'Estiagem'],
      [74, 'Drying', 'Secagem'],
    ],
    path: 'weather.md#puddle-models',
  },
  gust: {
    label: ['Wind', 'Vento'],
    system: ['Wind · Plant mechanics', 'Vento · Mecânica vegetal'],
    title: ['The air slows first', 'O vento cede primeiro'],
    story: [
      'Follow the tip of the tall pine. A gust hits, the trunk bends and the crown stays tilted as the air calms. The same field moves grass and carries precipitation. Here a mean flow, two gusts, turbulence and a local jet combine into a different velocity vector at each point.',
      'Siga a ponta do pinheiro alto. A rajada dobra o tronco e a copa continua inclinada quando o ar se acalma. O mesmo campo move a grama e desvia a precipitação. Aqui, o vento médio, duas rajadas, turbulência e uma corrente local se somam em um vetor de velocidade diferente em cada ponto.',
    ],
    labels: [
      ['Air speed at marker', 'Velocidade na marca', 'm/s'],
      ['Wind along X', 'Vento no eixo X', 'm/s'],
      ['Wind along Z', 'Vento no eixo Z', 'm/s'],
    ],
    phases: [
      [0, 'Calm', 'Calmaria'],
      [15, 'Gust', 'Rajada'],
      [41, 'Lean', 'Flexão'],
      [55, 'Wind drops', 'Alívio'],
      [84, 'Recovery', 'Retorno'],
    ],
    path: 'wind.md#trees-in-strong-wind',
  },
  horizon: {
    label: ['Horizon', 'Horizon'],
    system: ['Ignis Horizon · Rendering', 'Ignis Horizon · Renderização'],
    title: ['From blades to ridges', 'Do capim à serra'],
    story: [
      'As the camera tilts up, Horizon checks which mesh instances enter the view. Grass uses shared geometry and selects plant parts at different detail levels. These counters describe the camera pass and grass selection in this capture. Collision still uses the physical terrain.',
      'Ao erguer a câmera, o Horizon verifica quais instâncias de malha entram no campo de visão. A grama compartilha geometria e seleciona partes das plantas em diferentes níveis de detalhe. Os contadores mostram a seleção da câmera e da grama nesta captura. A colisão continua usando o terreno físico.',
    ],
    labels: [
      ['Mesh instances in view', 'Instâncias no campo de visão', ''],
      ['Instances culled', 'Instâncias descartadas', ''],
      ['Grass triangles selected', 'Triângulos de grama selecionados', ''],
    ],
    phases: [
      [0, 'Ground', 'Chão'],
      [26, 'Meadow', 'Campo'],
      [48, 'Pines', 'Pinheiros'],
      [75, 'Ridges', 'Serra'],
    ],
    path: 'horizon-automatic.md',
  },
  crown: {
    label: ['Needles', 'Folhagem'],
    system: ['Materials · Snow interception', 'Materiais · Interceptação de neve'],
    title: ['One branch, two surfaces', 'Um galho, duas superfícies'],
    story: [
      'Needles wet faster than bark. As the temperature falls, the canopy catches snow. Watch the upper surfaces whiten and the edges gain relief. The gauges show wetness at the player’s position and snow held across the patch, in litres of water equivalent. This relief adds no mechanical load.',
      'As agulhas se molham antes da casca. Quando a temperatura cai, a copa intercepta neve. A face superior clareia e as bordas ganham relevo. Os dados mostram a saturação junto ao jogador e a neve nas copas da área, em litros de água equivalente. O relevo não adiciona peso aos galhos.',
    ],
    labels: [
      ['Leaf saturation', 'Saturação das folhas', '%'],
      ['Bark saturation', 'Saturação da casca', '%'],
      ['Snow on crowns', 'Neve nas copas', 'L'],
    ],
    phases: [
      [0, 'Dry', 'Seco'],
      [15, 'Rain', 'Chuva'],
      [36, 'Snowfall', 'Neve'],
      [60, 'Cover', 'Cobertura'],
      [76, 'Thaw', 'Degelo'],
    ],
    path: 'weather.md#snow-on-branches',
  },
  gas: {
    label: ['Dense gas', 'Gás denso'],
    system: ['Gases · Gravity current', 'Gases · Corrente de gravidade'],
    title: ['When the plume hits the ground', 'Quando a pluma toca o chão'],
    story: [
      'We placed a source above the meadow with a relative density of 1.6. Watch the readings rise as the plume reaches the ground. After six seconds we cut the source. The dense layer keeps spreading through the grass. Slope, pressure, friction and wind shape the flow on a 128 × 128 grid.',
      'Posicionamos uma fonte acima do campo com densidade relativa de 1,6. Observe quando as medições da camada saem do zero. Ao atingir o chão, a pluma alimenta uma corrente densa. Após seis segundos desligamos a fonte. A camada continua se espalhando pela grama. Inclinação, pressão, atrito e vento conduzem o fluxo numa grade de 128 × 128 células.',
    ],
    labels: [
      ['Layer volume', 'Volume da camada', 'm³'],
      ['Air speed', 'Velocidade do ar', 'm/s'],
      ['Moving cells', 'Células em movimento', ''],
    ],
    phases: [
      [0, 'Release', 'Emissão'],
      [25, 'Contact', 'Contato'],
      [38, 'Spread', 'Dispersão'],
      [74, 'Source off', 'Fonte fechada'],
    ],
    path: 'fluid-contacts.md#low-heavy-gas',
  },
  fog: {
    label: ['Fog', 'Neblina'],
    fps: 30,
    system: ['Gases · Wind and sunlight', 'Gases · Vento e luz solar'],
    title: ['Sunbeams through the fog', 'Raios de sol na neblina'],
    story: [
      'Keep an eye on the pine in the center. As the camera circles it, the sunbeams spread across the slope and fade from view. A light breeze carries five pockets of denser fog through a 188 × 170 m bank. Compare the four angles to see how the light changes in the same clearing.',
      'Observe o pinheiro no centro. Enquanto a câmera dá uma volta ao redor dele, os raios de sol se abrem sobre a encosta e saem de vista. Uma brisa leva cinco bolsões mais densos por um campo de neblina de 188 × 170 m. Compare os quatro ângulos para ver como a luz muda na mesma clareira.',
    ],
    labels: [
      ['Air speed', 'Velocidade do ar', 'm/s'],
      ['Wind along X', 'Vento no eixo X', 'm/s'],
      ['Wind along Z', 'Vento no eixo Z', 'm/s'],
    ],
    phases: [
      [0, '0°', '0°'],
      [154, '90°', '90°'],
      [240, '180°', '180°'],
      [326, '270°', '270°'],
    ],
    path: 'mist-banks.md',
  },
};

const $ = (id) => document.getElementById(id);
const movie = $('recording');
const watch = $('watch');
const refs = { current: 'thaw', lang: 'en' };
const keys = ['thaw', 'rain', 'crown', 'gust', 'fog', 'gas', 'horizon'].filter(
  (key) => frames[key]?.length,
);
const frameRate = () => studies[refs.current].fps ?? 12;
const posters = { thaw: 49, rain: 55, crown: 57, gust: 43, horizon: 69, gas: 49, fog: 0 };
const reduced = matchMedia('(prefers-reduced-motion: reduce)');
const canAnimate = () => !reduced.matches && !navigator.connection?.saveData;
let firstVisit = true;
let sample = -1;
let locale;
let phaseButtons;
let values;
const text = (pair) => pair[refs.lang === 'pt' ? 1 : 0];
const flow = document.createElement('figure');
flow.id = 'flow';
const ns = 'http://www.w3.org/2000/svg';
const plot = document.createElementNS(ns, 'svg');
plot.setAttribute('viewBox', '0 0 456 200');
plot.setAttribute('aria-hidden', 'true');
const legend = document.createElement('figcaption');
flow.append(plot, legend);
$('moments').after(flow);
const arrows = Array.from({ length: 72 }, () => {
  const path = document.createElementNS(ns, 'path');
  plot.append(path);
  return path;
});
function paintGrid(grid) {
  // The camera is oblique. This separate plan view uses +X right and +Z down.
  arrows.forEach((arrow, i) => {
    const dx = grid[2 * i] / 10,
      dz = grid[2 * i + 1] / 10;
    const speed = Math.hypot(dx, dz);
    const len = Math.min(41, speed * 0.72);
    const x = 28 + (i % 9) * 50,
      z = 16 + Math.floor(i / 9) * 24;
    const angle = (Math.atan2(dz, dx) * 180) / Math.PI;
    arrow.setAttribute('transform', 'translate(' + x + ' ' + z + ') rotate(' + angle + ')');
    arrow.setAttribute('stroke', i === 31 ? '#fff' : speed > 30 ? '#ff813e' : '#a0b8ab');
    arrow.setAttribute('d', len < 2 ? 'M-0.4 0h.8' : 'M' + -len / 2 + ' 0h' + len + 'm-4 -3 4 3-4 3');
  });
}
function readAt(seconds) {
  const data = frames[refs.current];
  if (!data) return;
  const index = Math.min(Math.floor(seconds * frameRate() + 0.0001), data.length - 1);
  if (index === sample || !data[index]) return;
  sample = index;
  const row = data[index];
  const phases = studies[refs.current].phases;
  let phase = 0;
  for (let i = 1; i < phases.length; i++) if (index >= phases[i][0]) phase = i;
  phaseButtons.forEach((button, i) => button.setAttribute('aria-current', String(i === phase)));
  $('phase').textContent =
    refs.current === 'fog'
      ? text(['Orbit', 'Órbita']) + ' · ' + row[4] + '°'
      : phaseButtons[phase].lastChild.textContent;
  $('clock').dateTime = 'PT' + (row[0] / 60).toFixed(3) + 'S';
  $('clock').textContent = '+' + locale.format(row[0] / 60) + ' s';
  values.forEach(
    (dd, i) => (dd.textContent = locale.format(row[i + 1]) + ' ' + studies[refs.current].labels[i][2]),
  );
  if (refs.current === 'gust') paintGrid(row[4]);
}
function showStudy(key) {
  const study = studies[key];
  const reset = key !== refs.current;
  refs.current = key;
  sample = -1;
  if (reset) {
    movie.pause();
    movie.poster = 'assets/aurora/systems/' + key + '.webp';
    movie.src = 'assets/aurora/systems/' + key + '.mp4';
    watch.hidden = false;
  }
  [...$('studies').children].forEach((button, i) =>
    button.setAttribute('aria-pressed', String(keys[i] === key)),
  );
  $('category').textContent = text(study.system);
  $('study-name').textContent = text(study.title);
  $('story').textContent = text(study.story);
  $('reference').href = docs + study.path;
  flow.hidden = key !== 'gust';
  legend.textContent = text([
    'Top view of 72 wind samples at 2 m. Longer arrows mean faster horizontal flow. The white sample gives the readings, including vertical speed in the total.',
    'Vista superior de 72 amostras a 2 m de altura. Setas longas indicam maior velocidade horizontal. A amostra branca dá as leituras. A velocidade total inclui a componente vertical.',
  ]);
  phaseButtons = study.phases.map(([index, en, pt]) => {
    const button = document.createElement('button');
    const stamp = document.createElement('span');
    stamp.textContent = (index / frameRate()).toFixed(1).replace('.', refs.lang === 'pt' ? ',' : '.') + ' s';
    button.append(stamp, text([en, pt]));
    button.onclick = () => {
      watch.hidden = true;
      movie.pause();
      movie.preload = 'auto';
      movie.currentTime = (index + 0.1) / frameRate();
      readAt(movie.currentTime);
    };
    return button;
  });
  $('moments').replaceChildren(...phaseButtons);
  $('readings').replaceChildren();
  values = study.labels.map((pair) => {
    const row = document.createElement('div');
    const dt = document.createElement('dt');
    const dd = document.createElement('dd');
    dt.textContent = text(pair);
    row.append(dt, dd);
    $('readings').append(row);
    return dd;
  });
  readAt(watch.hidden || movie.ended ? movie.currentTime : posters[key] / frameRate());
  if (reset && !firstVisit && canAnimate())
    movie.play().catch(() => {
      watch.hidden = false;
    });
}
watch.onclick = () =>
  movie.play().catch(() => {
    watch.hidden = true;
  });
movie.onplay = () => {
  watch.hidden = true;
  readAt(movie.currentTime);
};
movie.onseeking = () => {
  watch.hidden = true;
};
movie.onended = () => {
  watch.hidden = false;
};
movie.onseeked = () => readAt(movie.currentTime);
if ('requestVideoFrameCallback' in movie) {
  function sync(_, frame) {
    readAt(frame.mediaTime);
    movie.requestVideoFrameCallback(sync);
  }
  movie.requestVideoFrameCallback(sync);
} else {
  movie.ontimeupdate = () => readAt(movie.currentTime);
}
new IntersectionObserver(
  ([entry]) => {
    if (!entry.isIntersecting) movie.pause();
    if (entry.intersectionRatio >= 0.55 && firstVisit) {
      firstVisit = false;
      if (canAnimate() && watch.hidden === false && movie.currentTime === 0)
        movie.play().catch(() => {
          watch.hidden = false;
        });
    }
  },
  { threshold: [0, 0.55] },
).observe(movie);
document.addEventListener('visibilitychange', () => {
  if (document.hidden) movie.pause();
});

export function renderStudies(lang) {
  refs.lang = lang;
  locale = new Intl.NumberFormat(lang === 'pt' ? 'pt-BR' : 'en-US', { maximumFractionDigits: 2 });
  $('studies').replaceChildren(
    ...keys.map((key, i) => {
      const button = document.createElement('button');
      const number = document.createElement('small');
      number.textContent = String(i + 1).padStart(2, '0');
      button.append(number, text(studies[key].label));
      button.onclick = () => {
        if (key === refs.current) return;
        const url = new URL(location.href);
        url.searchParams.set('study', key);
        url.hash = 'engine';
        history.replaceState(null, '', url);
        showStudy(key);
      };
      return button;
    }),
  );
  const requested = new URL(location.href).searchParams.get('study');
  showStudy(keys.includes(requested) ? requested : refs.current);
  const expanded = [...$('library').children].map((item) => item.open);
  $('library').replaceChildren(
    ...library.map(([path, en, pt, bodyEn, bodyPt], i) => {
      const details = document.createElement('details');
      details.open = expanded[i] ?? i === 0;
      const heading = document.createElement('summary');
      heading.textContent = text([en, pt]);
      const copy = document.createElement('p');
      copy.textContent = text([bodyEn, bodyPt]);
      const link = document.createElement('a');
      link.className = 'inline';
      link.href = docs + path;
      link.textContent = text(['Read the documentation ↗', 'Ver documentação ↗']);
      details.append(heading, copy, link);
      return details;
    }),
  );
}
