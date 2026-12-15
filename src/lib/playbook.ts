import type { GameMode, ScoringConfig } from "./types";
import { formatShape, isBracket, isIndividual, isLeague, nextPow2 } from "./domain";
import { pointsOf, victoryMeta } from "./scoring";

export type Tone = "felt" | "brass" | "wine" | "azure" | "violet" | "clay";
export const TONE: Record<Tone, string> = {
  felt: "var(--felt)", brass: "var(--brass)", wine: "var(--wine)",
  azure: "var(--azure)", violet: "var(--violet)", clay: "var(--clay)",
};

export interface FlowStep {
  actor: "organizador" | "sistema" | "mesa";
  title: string;
  detail: string;
}

export interface Rule {
  label: string;
  value: string;
  tone: Tone;
}

export interface Playbook {
  id: GameMode;
  headline: string;
  pillars: { icon: string; label: string; value: string; detail: string; tone: Tone }[];
  flow: FlowStep[];
  rules: Rule[];
  bestFor: string[];
  avoidWhen: string[];
}

const TABLE_FLOW: FlowStep = {
  actor: "mesa",
  title: "Mesa -> partida -> resultado",
  detail:
    "O jogo nasce «Sem mesa». Atribuis um número (fica «À espera»), carregas em «Começar partida» (fica «A jogar») e só então podes lançar o marcador. Uma mesa só aceita uma partida a jogar de cada vez.",
};

export const PLAYBOOK: Record<GameMode, Playbook> = {
  fixed_pairs: {
    id: "fixed_pairs",
    headline: "Tu trazes as equipas feitas. O sistema emparelha por nível, ronda a ronda, até alguém atingir o alvo.",
    pillars: [
      { icon: "📝", label: "Inscreves", value: "Equipas prontas", tone: "felt",
        detail: "Cada inscrição é uma equipa com o número exato de pessoas definido. Podes dar-lhe um nome." },
      { icon: "🔁", label: "Rondas", value: "Manuais, por nível", tone: "violet",
        detail: "Terminas todos os jogos da ronda e carregas em «Próxima ronda». O sistema volta a emparelhar." },
      { icon: "🏁", label: "Fecha quando", value: "Alguém atinge o alvo", tone: "brass",
        detail: "Vitórias, pontos na tabela ou número de rondas - escolhes tu nas definições de pontuação." },
    ],
    flow: [
      { actor: "organizador", title: "Inscrever equipas", detail: "Mínimo 2 equipas. Cada uma com exatamente N pessoas. Nome da equipa é opcional - sem nome, mostra os nomes das pessoas." },
      { actor: "sistema", title: "Arrancar -> Ronda 1", detail: "Ordena as equipas por vitórias, depois diferença de marcador, depois marcados. Emparelha as mais fortes entre si. No arranque estão todas a zero, por isso segue a ordem de inscrição." },
      { actor: "sistema", title: "Evitar repetições", detail: "Procura uma combinação em que ninguém volte a defrontar quem já defrontou. Se já não houver combinação inédita possível, aceita a repetição em vez de bloquear o torneio." },
      TABLE_FLOW,
      { actor: "organizador", title: "Próxima ronda", detail: "Só fica disponível quando todos os jogos da ronda atual estão terminados. Atalho: Ctrl+Enter. As mesas voltam a zero - cada ronda atribui mesas de novo." },
      { actor: "sistema", title: "Fecho", detail: "Ao pedir a ronda seguinte, o sistema verifica o alvo. Se alguém já o atingiu, o torneio passa a «Concluído» e a ronda não é gerada." },
    ],
    rules: [
      { label: "Equipas novas a meio", value: "Sim - entram na ronda seguinte", tone: "felt" },
      { label: "Número ímpar de equipas", value: "Uma fica isenta (vitória configurável)", tone: "brass" },
      { label: "Confrontos repetidos", value: "Evitados sempre que possível", tone: "azure" },
      { label: "Classificação", value: "Por equipa", tone: "violet" },
      { label: "Reverter resultado", value: "Só da última ronda (ou configurável)", tone: "clay" },
    ],
    bestFor: ["Sueca de duplas fixas", "Grupos que já vêm organizados", "Noites longas sem número fixo de rondas"],
    avoidWhen: ["As pessoas não têm equipa e queres que o sistema as junte", "Queres um campeão por eliminatória direta"],
  },

  random_once: {
    id: "random_once",
    headline: "Inscreves pessoas soltas. O sistema sorteia as equipas uma vez no arranque e elas ficam fixas até ao fim.",
    pillars: [
      { icon: "🙋", label: "Inscreves", value: "Pessoas individuais", tone: "brass",
        detail: "O total tem de ser múltiplo do tamanho de equipa. Mínimo: duas equipas cheias." },
      { icon: "🎲", label: "Rondas", value: "Sorteio único + manuais", tone: "violet",
        detail: "As equipas são sorteadas no arranque. Depois, rondas manuais e emparelhamento por nível, como nas Equipas Fixas." },
      { icon: "🏁", label: "Fecha quando", value: "Alguém atinge o alvo", tone: "brass",
        detail: "Igual às Equipas Fixas: vitórias, pontos ou rondas." },
    ],
    flow: [
      { actor: "organizador", title: "Inscrever pessoas", detail: "Uma a uma ou colando uma lista. Não há equipas nesta fase - só nomes." },
      { actor: "sistema", title: "Arrancar -> sorteio", detail: "Baralha as pessoas com a seed do torneio e corta em blocos do tamanho definido. A mesma seed dá sempre o mesmo sorteio - reiniciar sem «novo sorteio» repete as equipas." },
      { actor: "sistema", title: "Ronda 1 por nível", detail: "A partir daqui as equipas são fixas e o emparelhamento é o mesmo das Equipas Fixas." },
      TABLE_FLOW,
      { actor: "organizador", title: "Próxima ronda", detail: "Manual, quando todos os jogos da ronda estiverem terminados." },
      { actor: "sistema", title: "Fecho", detail: "Verifica o alvo antes de gerar a ronda seguinte." },
    ],
    rules: [
      { label: "Total de pessoas", value: "Múltiplo exato do tamanho de equipa", tone: "brass" },
      { label: "Pessoas novas a meio", value: "Ficam na lista, mas não entram nas equipas já sorteadas", tone: "clay" },
      { label: "Re-sortear", value: "Reiniciar jogos + «novo sorteio»", tone: "violet" },
      { label: "Número ímpar de equipas", value: "Uma fica isenta (vitória configurável)", tone: "brass" },
      { label: "Classificação", value: "Por equipa", tone: "violet" },
    ],
    bestFor: ["Sueca com gente que chega à sorte", "Misturar níveis de propósito", "Evitar panelinhas"],
    avoidWhen: ["As equipas já estão feitas e não queres mexer", "Queres parceiros diferentes a cada ronda"],
  },

  rotating: {
    id: "rotating",
    headline: "Cada ronda tem equipas novas. Ninguém repete parceiro enquanto houver combinações por usar. A classificação é individual.",
    pillars: [
      { icon: "🙋", label: "Inscreves", value: "Pessoas individuais", tone: "violet",
        detail: "Múltiplo exato do tamanho de equipa, mínimo duas equipas cheias." },
      { icon: "🔄", label: "Rondas", value: "Equipas novas sempre", tone: "violet",
        detail: "A cada ronda o sistema forma equipas diferentes, evitando repetir parcerias já usadas." },
      { icon: "🏁", label: "Fecha quando", value: "Uma pessoa atinge o alvo", tone: "brass",
        detail: "O alvo conta vitórias individuais, não de equipa - porque a equipa muda a cada ronda." },
    ],
    flow: [
      { actor: "organizador", title: "Inscrever pessoas", detail: "Só nomes. As equipas nunca são fixas neste formato." },
      { actor: "sistema", title: "Arrancar -> equipas da ronda 1", detail: "Forma os primeiros grupos e regista as parcerias usadas." },
      { actor: "sistema", title: "Ronda seguinte -> equipas novas", detail: "Baralha, e para cada pessoa procura um parceiro que ainda não tenha tido. Só aceita repetir quando já não há alternativa. Depois ordena os grupos pela soma das vitórias dos membros e emparelha os mais fortes entre si." },
      { actor: "sistema", title: "Isenção", detail: "Se sobrar um grupo, fica isento e passa (com ou sem vitória conforme configuração)." },
      TABLE_FLOW,
      { actor: "sistema", title: "Pontos vão para as pessoas", detail: "Cada resultado soma vitórias/empates/derrotas e marcadores a cada membro da equipa. As equipas da ronda são descartadas na ronda seguinte." },
    ],
    rules: [
      { label: "Parceiros repetidos", value: "Evitados até esgotar as combinações", tone: "violet" },
      { label: "Pessoas novas a meio", value: "Sim - entram no sorteio da ronda seguinte", tone: "felt" },
      { label: "Total de pessoas", value: "Tem de continuar múltiplo do tamanho", tone: "brass" },
      { label: "Classificação", value: "Individual (pessoas)", tone: "violet" },
      { label: "Alvo", value: "Conta vitórias individuais", tone: "brass" },
    ],
    bestFor: ["Sueca social", "Grupos que se querem misturar", "Quando o mérito é de cada jogador"],
    avoidWhen: ["As duplas são fixas e treinadas juntas", "Queres uma tabela de equipas no fim"],
  },

  knockout: {
    id: "knockout",
    headline: "Perde, sai. O quadro inteiro é criado no arranque e o vencedor de cada jogo avança sozinho até à final.",
    pillars: [
      { icon: "📝", label: "Inscreves", value: "Equipas (ou avulsos)", tone: "wine",
        detail: "Equipas nomeadas, ou pessoas soltas em número múltiplo do tamanho - o sistema agrupa-as no arranque." },
      { icon: "🌳", label: "Rondas", value: "Automáticas, sem botão", tone: "wine",
        detail: "Não há «Próxima ronda». Cada resultado preenche sozinho o jogo da ronda seguinte." },
      { icon: "🏁", label: "Fecha quando", value: "A final termina", tone: "brass",
        detail: "Não há alvo de vitórias. Ganha quem vencer o último jogo do quadro." },
    ],
    flow: [
      { actor: "organizador", title: "Inscrever equipas", detail: "Mínimo 2. Qualquer número serve - o quadro arredonda para a potência de 2 seguinte e distribui as isenções." },
      { actor: "sistema", title: "Arrancar -> quadro completo", detail: "Cria todos os jogos de todas as rondas de uma vez. Os jogos ainda sem participantes ficam como «A definir» e não aceitam mesa." },
      { actor: "sistema", title: "Isenções (byes)", detail: "Com 5 equipas o quadro é de 8: 3 equipas passam à ronda seguinte sem jogar. As isenções são resolvidas e propagadas logo no arranque." },
      TABLE_FLOW,
      { actor: "sistema", title: "Propagação", detail: "Ao lançar o resultado, o vencedor entra automaticamente no jogo seguinte. Jogo de posição par -> lado A; posição ímpar -> lado B." },
      { actor: "sistema", title: "Fecho", detail: "Quando não resta nenhum jogo por terminar, o torneio passa a «Concluído» e o vencedor da final é o campeão." },
    ],
    rules: [
      { label: "Empates", value: "Nunca - alguém tem de passar", tone: "clay" },
      { label: "Equipas novas a meio", value: "Não. Quadro fechado depois de arrancar", tone: "clay" },
      { label: "Próxima ronda manual", value: "Não existe - avança sozinho", tone: "wine" },
      { label: "Reverter resultado", value: "Desfaz resultados seguintes automaticamente", tone: "brass" },
      { label: "Alvo de vitórias", value: "Ignorado - manda o quadro", tone: "wine" },
    ],
    bestFor: ["Futebol de eliminatória", "Duelos 1v1", "Eventos com hora de fim marcada"],
    avoidWhen: ["Queres que todos joguem o mesmo número de jogos", "Precisas de acrescentar equipas a meio"],
  },

  league: {
    id: "league",
    headline: "Todos contra todos, uma vez. Calendário inteiro gerado no arranque pelo algoritmo do círculo. A tabela de pontos é tua.",
    pillars: [
      { icon: "📝", label: "Inscreves", value: "Equipas (ou avulsos)", tone: "azure",
        detail: "Equipas nomeadas, ou pessoas soltas em número múltiplo do tamanho de equipa." },
      { icon: "📅", label: "Rondas", value: "Jornadas fixas, todas já criadas", tone: "azure",
        detail: "N equipas -> N-1 jornadas (ou N se for ímpar, com isenções). Não há «Próxima ronda»." },
      { icon: "🏁", label: "Fecha quando", value: "A última jornada termina", tone: "brass",
        detail: "Ganha quem tiver mais pontos na tabela que configuraste. Não há alvo de vitórias." },
    ],
    flow: [
      { actor: "organizador", title: "Inscrever equipas", detail: "Mínimo 2. O número de jornadas fica determinado aqui e não muda." },
      { actor: "sistema", title: "Arrancar -> calendário completo", detail: "Algoritmo do círculo: fixa uma equipa e roda as outras a cada jornada. Garante que todos se defrontam exatamente uma vez, sem repetições nem falhas." },
      { actor: "sistema", title: "Isenções", detail: "Com número ímpar de equipas, cada jornada tem uma equipa isenta. Ao longo do calendário, todas ficam isentas uma vez." },
      TABLE_FLOW,
      { actor: "organizador", title: "Jogar as jornadas por qualquer ordem", detail: "Podes atribuir mesas e jogar a jornada 3 antes da 1 - o calendário já existe todo. A classificação recalcula-se a cada resultado." },
      { actor: "sistema", title: "Fecho e desempate", detail: "Fecha quando todos os jogos terminam. Ordena por pontos, depois diferença de marcador, depois marcados." },
    ],
    rules: [
      { label: "Empates", value: "Permitidos (e configuráveis)", tone: "azure" },
      { label: "Tabela de pontos", value: "Vitória / empate / derrota à tua escolha", tone: "felt" },
      { label: "Equipas novas a meio", value: "Não. Calendário fechado", tone: "clay" },
      { label: "Reverter resultado", value: "Livre em qualquer jornada", tone: "felt" },
      { label: "Confrontos", value: "Todos contra todos, exatamente uma vez", tone: "azure" },
    ],
    bestFor: ["Campeonatos de futebol", "Ligas de sueca com tabela de pontos", "Quando todos devem jogar o mesmo número de jogos"],
    avoidWhen: ["Tens pouco tempo - o número de jogos cresce ao quadrado", "Precisas de acrescentar equipas depois de arrancar"],
  },
};

export const COMPARE_AXES: Array<{ label: string; get: (m: GameMode) => string }> = [
  { label: "O que inscreves", get: (m) => (isIndividual(m) ? "Pessoas" : "Equipas") },
  { label: "Formação das equipas", get: (m) =>
      m === "fixed_pairs" ? "Já vêm feitas"
      : m === "random_once" ? "Sorteadas 1× no arranque"
      : m === "rotating" ? "Novas a cada ronda"
      : "Feitas ou agrupadas no arranque" },
  { label: "Como nascem as rondas", get: (m) =>
      isBracket(m) ? "Quadro todo no arranque"
      : isLeague(m) ? "Calendário todo no arranque"
      : "Uma de cada vez, a pedido" },
  { label: "Botão «Próxima ronda»", get: (m) => (isBracket(m) || isLeague(m) ? "Não existe" : "Sim, manual") },
  { label: "Emparelhamento", get: (m) =>
      isBracket(m) ? "Quadro fixo com isenções"
      : isLeague(m) ? "Todos contra todos"
      : "Por nível (suíço), sem repetições" },
  { label: "Número ímpar", get: (m) =>
      isLeague(m) ? "Isenção por jornada, rotativa"
      : isBracket(m) ? "Isenções na ronda 1"
      : "Uma equipa isenta por ronda" },
  { label: "Empates", get: (m) => (isBracket(m) ? "Proibidos" : "Configurável") },
  { label: "Como fecha", get: (m) =>
      isBracket(m) ? "Vencer a final"
      : isLeague(m) ? "Última jornada jogada"
      : "Atingir o alvo configurado" },
  { label: "Classificação", get: (m) =>
      m === "rotating" ? "Individual (pessoas)" : isLeague(m) ? "Pontos V/E/D" : "Vitórias ou pontos" },
  { label: "Acrescentar a meio", get: (m) =>
      m === "fixed_pairs" ? "Equipas - sim"
      : m === "rotating" ? "Pessoas - sim"
      : m === "random_once" ? "Pessoas ficam de fora do sorteio"
      : "Não, quadro fechado" },
  { label: "Reverter um resultado", get: (m) =>
      isBracket(m) ? "Desfaz propagação seguinte"
      : isLeague(m) ? "Qualquer jornada"
      : "Última ronda (ou qualquer se ativo)" },
];

export interface WorkedExample {
  teams: number;
  loose: number;
  rounds: number;
  games: number;
  perRound: number;
  byes: number;
  lines: string[];
  warning: string | null;
}

export function workedExample(
  mode: string, participants: number, teamSize: number, s: ScoringConfig
): WorkedExample {
  const shape = formatShape(mode, participants, teamSize, s.target_wins);
  const individual = isIndividual(mode);
  const unit = individual ? "pessoas" : "equipas";
  const lines: string[] = [];
  let warning: string | null = null;

  if (participants <= 0) {
    return { ...shape, lines: ["Ainda sem inscritos - usa o simulador acima para prever o formato."], warning: null };
  }

  if (individual) {
    lines.push(`${participants} pessoas ÷ ${teamSize} por equipa = ${shape.teams} equipas.`);
    if (shape.loose > 0) {
      warning = `${shape.loose} pessoa(s) sobram. O arranque é recusado até o total ser múltiplo de ${teamSize}.`;
    }
  } else {
    lines.push(`${participants} equipas de ${teamSize} pessoa(s) = ${participants * teamSize} pessoas em jogo.`);
  }

  if (shape.teams < 2) {
    warning = `Precisas de pelo menos 2 equipas. Com ${participants} ${unit} ainda não dá.`;
    return { ...shape, lines, warning };
  }

  if (isBracket(mode)) {
    const size = nextPow2(shape.teams);
    const r1Real = size / 2 - shape.byes;
    lines.push(`Quadro de ${size}: ${shape.byes} isenção(ões) na ronda 1, ${r1Real} jogo(s) real(is).`);
    lines.push(`${shape.rounds} rondas até à final · ${shape.games} jogos no total (equipas - 1).`);
    lines.push("Cada resultado preenche sozinho o jogo seguinte. Não há botão de próxima ronda.");
    lines.push("Ganha quem vencer a final - o alvo de vitórias é ignorado neste formato.");
  } else if (isLeague(mode)) {
    lines.push(`${shape.rounds} jornadas · ${shape.perRound} jogo(s) por jornada · ${shape.games} jogos no total.`);
    lines.push("Todos se defrontam exatamente uma vez. O calendário fica todo criado no arranque.");
    if (shape.byes > 0) lines.push(`Número ímpar: cada equipa fica isenta uma vez (${shape.byes} isenções no total).`);
    lines.push("Fecha quando a última jornada terminar. Ordena por pontos, diferença e marcados.");
  } else {
    lines.push(`${shape.perRound} jogo(s) por ronda.`);
    if (shape.byes > 0) lines.push("Número ímpar de equipas: uma fica isenta em cada ronda.");
    const v = victoryMeta(s.victory);
    if (s.victory === "rounds") {
      lines.push(`Fecha ao fim de ${s.target_wins} rondas · cerca de ${shape.games} jogos.`);
      lines.push("Ganha a melhor classificação no fim, não quem chegar primeiro a um alvo.");
    } else {
      const need = s.victory === "points"
        ? Math.ceil(s.target_wins / Math.max(1, s.win_points))
        : s.target_wins;
      lines.push(`Fecha quando alguém chegar a ${s.target_wins} ${v.unit} - na prática ~${need} ronda(s) para o vencedor.`);
      lines.push(`Estimativa total: ${need} rondas × ${shape.perRound} jogos ≈ ${need * shape.perRound} jogos.`);
    }
    if (mode === "rotating") lines.push("As equipas mudam a cada ronda; o alvo conta vitórias individuais.");
    if (mode === "random_once") lines.push("As equipas são sorteadas uma vez e mantêm-se até ao fim.");
  }

  if (s.unit === "player" && s.mode !== "split") {
    lines.push(`Contagem por pessoa: cada ponto lançado vale ${teamSize} para a equipa.`);
  }
  if (s.mode === "race") lines.push(`Cada jogo só fecha quando um lado chega a ${s.target}.`);
  if (s.mode === "split") lines.push(`Cada jogo divide um total fixo de ${s.target} entre os dois lados.`);
  if (s.allow_draws && !isBracket(mode)) {
    lines.push(`Empate vale ${s.draw_points} ponto(s) para cada lado (vitória vale ${s.win_points}).`);
  }

  return { ...shape, lines, warning };
}

export interface NextAction {
  tone: Tone;
  title: string;
  detail: string;
}

export function nextAction(a: {
  mode: string; isAdmin: boolean; status: string; round: number;
  total: number; draft: number; pending: number; playing: number; finished: number;
  hasWinner: boolean; scoring: ScoringConfig;
}): NextAction {
  if (a.hasWinner) {
    return { tone: "brass", title: "Torneio concluído",
      detail: isBracket(a.mode)
        ? "A final foi jogada. O campeão está no banner acima; podes exportar o arquivo ou reverter a final para a corrigir."
        : isLeague(a.mode)
        ? "Todas as jornadas foram jogadas. A classificação final está à direita."
        : "Alguém atingiu o alvo. Podes exportar o arquivo ou reiniciar os jogos na Gestão." };
  }
  if (a.status === "registration" || a.round === 0) {
    return { tone: "brass", title: "Ainda não arrancou",
      detail: isIndividual(a.mode)
        ? "Inscreve pessoas na página de Inscrições. O sorteio das equipas acontece no arranque."
        : "Inscreve equipas na página de Inscrições. Precisas de pelo menos 2 para arrancar." };
  }
  if (a.playing > 0) {
    return { tone: "felt", title: `${a.playing} partida(s) a jogar`,
      detail: "Quando uma mesa acabar, carrega em «Lançar resultado» nessa linha. O marcador só é aceite com a partida no estado «A jogar»." };
  }
  if (a.pending > 0) {
    return { tone: "brass", title: `${a.pending} mesa(s) à espera de começar`,
      detail: "As mesas já estão atribuídas. Carrega em «Começar partida» em cada uma para libertar o lançamento de resultado." };
  }
  if (a.draft > 0) {
    return { tone: "wine", title: `${a.draft} jogo(s) sem mesa`,
      detail: "Atribui um número de mesa a cada jogo. Podes selecionar vários e usar «Atribuir em série» para numerar a partir de um valor." };
  }
  const left = a.total - a.finished;
  if (left > 0) {
    return { tone: "azure", title: `${left} jogo(s) por apurar`,
      detail: isBracket(a.mode)
        ? "São jogos de rondas seguintes que ainda não têm os dois participantes. Preenchem-se sozinhos à medida que lanças os resultados desta ronda."
        : "Termina os jogos em falta para poderes avançar." };
  }
  if (isBracket(a.mode)) {
    return { tone: "felt", title: "Ronda terminada",
      detail: "Os vencedores já subiram no quadro. Vai à ronda seguinte e atribui mesas aos jogos que ficaram com os dois lados definidos." };
  }
  if (isLeague(a.mode)) {
    return { tone: "felt", title: "Jornada terminada",
      detail: "Passa à jornada seguinte no separador «Jornadas» e atribui mesas. Não há botão de próxima ronda - o calendário já existe todo." };
  }
  const v = victoryMeta(a.scoring.victory);
  return { tone: "violet", title: "Ronda terminada - podes avançar",
    detail: a.isAdmin
      ? `Carrega em «Próxima ronda» (Ctrl+Enter). Antes de gerar, o sistema verifica se alguém já chegou a ${a.scoring.target_wins} ${v.unit}.`
      : "A organização vai gerar a próxima ronda. As mesas voltam a zero quando isso acontecer." };
}

export function progressOf(
  s: ScoringConfig,
  t: { wins: number; draws: number; losses: number; penalty_points?: number }
) {
  return s.victory === "points" ? pointsOf(s, t) : t.wins + (t.penalty_points ?? 0);
}
