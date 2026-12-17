let gameState = null;
let selectedMove = null;

const SUIT_SYMBOLS = { hearts: "♥", diamonds: "♦", clubs: "♣", spades: "♠" };

function rankLabel(rank) {
  if (rank === 1) return "A";
  if (rank === 11) return "J";
  if (rank === 12) return "Q";
  if (rank === 13) return "K";
  return String(rank);
}

function samePile(a, b) {
  return Boolean(a && b && a.pile === b.pile && a.index === b.index);
}

function isCardHinted(pileRef, idx) {
  return Boolean(gameState && gameState.hint && samePile(gameState.hint.from, pileRef) && gameState.hint.card_index === idx);
}

function isTargetHinted(pileRef) {
  return Boolean(gameState && gameState.hint && samePile(gameState.hint.to, pileRef));
}

function createCardEl(card, pileRef, idx, isSelected, isHinted) {
  const el = document.createElement("div");
  el.className = "card";
  if (!card.face_up) {
    el.classList.add("face-down");
    // The Coffee Friends 55 wordmark, three centred lines — Rod, 2026-12-17:
    // "Coffee, Friends below that, and fifty five centered below that."
    //
    // WHY: solitaire shows many face-down cards, so every one of them is a piece
    // of branding. A pattern alone says "a card"; the name says whose card.
    const mark = document.createElement("span");
    mark.className = "card-back-mark";
    mark.innerHTML = "<span>Coffee</span><span>Friends</span><span>55</span>";
    el.appendChild(mark);
    return el;
  }
  if (card.suit === "hearts" || card.suit === "diamonds") el.classList.add("red");
  if (isSelected) el.classList.add("selected");
  if (isHinted) el.classList.add("hinted");

  const sym = SUIT_SYMBOLS[card.suit] || "";
  const rank = rankLabel(card.rank);
  el.innerHTML = `<div class="card-top"><span class="card-rank">${rank}</span><span class="card-suit-small">${sym}</span></div><div class="card-center">${sym}</div><div class="card-bottom"><span class="card-rank">${rank}</span><span class="card-suit-small">${sym}</span></div>`;
  el.addEventListener("click", (ev) => {
    ev.stopPropagation();
    handleCardClick(pileRef, idx);
  });
  return el;
}

async function fetchState() {
  gameState = await (await fetch("/api/state")).json();
  render();
}

async function handleDraw() {
  selectedMove = null;
  gameState = await (await fetch("/api/draw", { method: "POST" })).json();
  render();
}

async function handleNewDeal() {
  selectedMove = null;
  const drawCount = Number(document.getElementById("drawModeSelect").value);
  gameState = await (await fetch("/api/new", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ draw_count: drawCount })
  })).json();
  render();
}

async function handleUndo() {
  selectedMove = null;
  gameState = await (await fetch("/api/undo", { method: "POST" })).json();
  render();
}

async function handleHint() {
  gameState = await (await fetch("/api/hint", { method: "POST" })).json();
  render();
}

async function submitMove(from, cardIndex, to) {
  gameState = await (await fetch("/api/move", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ from, card_index: cardIndex, to })
  })).json();
  selectedMove = null;
  render();
}

function handleCardClick(pileRef, idx) {
  if (!gameState) return;
  if (selectedMove && samePile(selectedMove.from, pileRef) && selectedMove.cardIndex === idx) {
    selectedMove = null;
    render();
    return;
  }
  if (selectedMove && (pileRef.pile === "tableau" || pileRef.pile === "foundation")) {
    submitMove(selectedMove.from, selectedMove.cardIndex, { pile: pileRef.pile, index: pileRef.index });
    return;
  }
  if (pileRef.pile === "waste" || pileRef.pile === "tableau" || pileRef.pile === "foundation") {
    selectedMove = { from: pileRef, cardIndex: idx };
    render();
  }
}

function handleDestinationClick(targetPile) {
  if (!gameState || !selectedMove) return;
  submitMove(selectedMove.from, selectedMove.cardIndex, targetPile);
}

function render() {
  if (!gameState) return;
  const b = gameState.board;
  document.getElementById("drawModeSelect").value = String(b.draw_count);
  document.getElementById("statusBadge").textContent = b.won ? "Won!" : "Play";
  document.getElementById("statusMessage").textContent = gameState.message;
  document.getElementById("movesCounter").textContent = `Moves: ${b.moves}`;
  document.getElementById("undoBtn").disabled = gameState.history.length === 0;

  const stockArea = document.getElementById("stockArea");
  stockArea.innerHTML = "";
  stockArea.className = "pile-box";
  if (isTargetHinted({ pile: "waste", index: null }) && b.stock.length > 0) stockArea.classList.add("drop-target");
  stockArea.onclick = () => handleDraw();
  if (b.stock.length > 0) {
    const backCard = document.createElement("div");
    backCard.className = "card face-down";
    // Same wordmark as every other face-down card, with the count as a small
    // badge in the corner rather than the headline — the count is a detail, the
    // brand is the thing a member sees.
    const mark = document.createElement("span");
    mark.className = "card-back-mark";
    mark.innerHTML = "<span>Coffee</span><span>Friends</span><span>55</span>";
    backCard.appendChild(mark);
    const count = document.createElement("span");
    count.className = "stock-count";
    count.textContent = `${b.stock.length}`;
    backCard.appendChild(count);
    stockArea.appendChild(backCard);
  } else {
    const emptyStock = document.createElement("span");
    emptyStock.className = "muted";
    emptyStock.textContent = b.waste.length > 0 ? "↻" : "—";
    stockArea.appendChild(emptyStock);
  }

  const wasteArea = document.getElementById("wasteArea");
  wasteArea.innerHTML = "";
  wasteArea.className = "pile-box";
  wasteArea.onclick = null;
  if (b.waste.length > 0) {
    const topIdx = b.waste.length - 1;
    const isSel = selectedMove && selectedMove.from.pile === "waste" && selectedMove.cardIndex === topIdx;
    wasteArea.appendChild(createCardEl(b.waste[topIdx], { pile: "waste", index: null }, topIdx, isSel, isCardHinted({ pile: "waste", index: null }, topIdx)));
  } else {
    const emptyWaste = document.createElement("span");
    emptyWaste.className = "muted";
    emptyWaste.textContent = "Empty";
    wasteArea.appendChild(emptyWaste);
  }

  const foundationsRow = document.getElementById("foundationsRow");
  foundationsRow.innerHTML = "";
  const fSymbols = ["♥", "♦", "♣", "♠"];
  for (let f = 0; f < 4; f++) {
    const slot = document.createElement("div");
    slot.className = "pile-slot";
    const lbl = document.createElement("div");
    lbl.className = "pile-label";
    lbl.textContent = `Ace · ${fSymbols[f]}`;
    slot.appendChild(lbl);

    const box = document.createElement("div");
    box.className = "pile-box";
    const targetRef = { pile: "foundation", index: f };
    if (selectedMove || isTargetHinted(targetRef)) box.classList.add("drop-target");
    box.onclick = () => handleDestinationClick(targetRef);

    const pile = b.foundations[f];
    if (pile.length > 0) {
      const topIdx = pile.length - 1;
      const isSel = selectedMove && selectedMove.from.pile === "foundation" && selectedMove.from.index === f && selectedMove.cardIndex === topIdx;
      box.appendChild(createCardEl(pile[topIdx], targetRef, topIdx, isSel, isCardHinted(targetRef, topIdx)));
    } else {
      const ph = document.createElement("span");
      ph.className = "muted";
      ph.textContent = fSymbols[f];
      box.appendChild(ph);
    }
    slot.appendChild(box);
    foundationsRow.appendChild(slot);
  }

  const tableauRow = document.getElementById("tableauRow");
  tableauRow.innerHTML = "";
  for (let col = 0; col < 7; col++) {
    const colEl = document.createElement("div");
    colEl.className = "tableau-col";
    const targetRef = { pile: "tableau", index: col };
    if (selectedMove || isTargetHinted(targetRef)) colEl.classList.add("drop-target");
    colEl.onclick = () => handleDestinationClick(targetRef);

    const stack = document.createElement("div");
    stack.className = "tableau-stack";
    const cards = b.tableau[col];
    if (cards.length === 0) {
      const emptyCol = document.createElement("span");
      emptyCol.className = "muted";
      emptyCol.textContent = "King";
      stack.appendChild(emptyCol);
    } else {
      cards.forEach((card, idx) => {
        const isSel = selectedMove && selectedMove.from.pile === "tableau" && selectedMove.from.index === col && idx >= selectedMove.cardIndex;
        stack.appendChild(createCardEl(card, targetRef, idx, isSel, isCardHinted(targetRef, idx)));
      });
    }
    colEl.appendChild(stack);
    tableauRow.appendChild(colEl);
  }
}

document.getElementById("newDealBtn").addEventListener("click", handleNewDeal);
document.getElementById("undoBtn").addEventListener("click", handleUndo);
document.getElementById("hintBtn").addEventListener("click", handleHint);
document.getElementById("drawModeSelect").addEventListener("change", handleNewDeal);

fetchState();
