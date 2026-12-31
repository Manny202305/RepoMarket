// A page for the repo market on Stellar testnet. No build step.
const {
  Account, Address, Asset, BASE_FEE, Contract, Keypair, Networks, Operation, TransactionBuilder, nativeToScVal,
  rpc, scValToNative, xdr,
} = window.StellarSdk;
const freighter = window.freighterApi;

const PASSPHRASE = Networks.TESTNET;
const server = new rpc.Server("https://soroban-testnet.stellar.org");
const EXPLORER = "https://stellar.expert/explorer/testnet";
const ONE = 10_000_000n; // Every mock token uses 7 decimals.
const DEMO_KEY = "repo-demo-wallet"; // A testnet-only key, kept in this browser.
const TOKENS = ["USTRY", "USDY", "deJTRSY", "CETES", "USDC", "EURC"];
const TEST_AMOUNT = { USTRY: 20000, USDY: 20000, deJTRSY: 20000, CETES: 400000, USDC: 1000, EURC: 1000 };

const $ = (id) => document.getElementById(id);
const addresses = await (await fetch("addresses.json")).json();
const market = new Contract(addresses.market);
const nameOf = (address) => TOKENS.find((t) => addresses[t] === address) ?? "Unknown token";
let pairs = [];
let wallet = null; // { address, sign(xdr) }
let balances = {};
let busy = false;
let quoteRun = 0;
let currentQuote = null;

// ---- Amounts ----
const format = (units, digits = 2) =>
  (Number(units) / 1e7).toLocaleString("en-US", { minimumFractionDigits: digits, maximumFractionDigits: digits });
function parseAmount(text) {
  const match = text.replaceAll(",", "").trim().match(/^(\d{1,12})(?:\.(\d{1,7}))?$/);
  return match ? BigInt(match[1]) * ONE + BigInt((match[2] ?? "").padEnd(7, "0")) : null;
}
const when = (seconds) =>
  new Date(Number(seconds) * 1000).toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });

// ---- Contract calls ----
const ERRORS = {
  2: "Those terms are not allowed. Check the amount and haircut.",
  3: "The price is out of date or out of range.",
  4: "The amount changed too much. Try again.",
  6: "This repo is already closed.",
  7: "The deadline has passed, so this repo can no longer be bought back.",
  9: "That pair is not supported.",
  10: "You do not have enough of that token.",
  13: "Your wallet is not set up for that token yet. Get test tokens first.",
};
function explain(error) {
  const text = String(error?.message ?? error);
  const code = text.match(/Error\(Contract, #(\d+)\)/)?.[1];
  if (!code) return text.length > 200 ? `${text.slice(0, 200)}...` : text;
  return ERRORS[code] ?? `Blend rejected this (error ${code}). The pool may not have enough to lend.`;
}
const address = (value) => new Address(value).toScVal();
const i128 = (value) => nativeToScVal(value, { type: "i128" });
const u64 = (value) => nativeToScVal(value, { type: "u64" });
const symbol = (value) => xdr.ScVal.scvSymbol(value);
// Struct fields must be in alphabetical order.
const termsValue = (t) =>
  xdr.ScVal.scvMap(
    [
      ["cash", address(t.cash)],
      ["collateral", address(t.collateral)],
      ["haircut_bps", nativeToScVal(t.haircut, { type: "u32" })],
      ["quantity", i128(t.quantity)],
      ["term", u64(t.term)],
    ].map(([key, val]) => new xdr.ScMapEntry({ key: symbol(key), val })),
  );

function build(source, ...operations) {
  const builder = new TransactionBuilder(source, { fee: String(Number(BASE_FEE) * 100), networkPassphrase: PASSPHRASE });
  operations.forEach((operation) => builder.addOperation(operation));
  return builder.setTimeout(120).build();
}
async function view(contract, fn, ...args) {
  const source = new Account(addresses.deployer, "0"); // Reads need any address and no signature.
  const result = await server.simulateTransaction(build(source, contract.call(fn, ...args)));
  if (rpc.Api.isSimulationError(result)) throw new Error(result.error);
  return scValToNative(result.result.retval);
}
async function send(...operations) {
  const contractCall = operations.length === 1 && operations[0].body.type === "invokeHostFunction";
  let tx = build(await server.getAccount(wallet.address), ...operations);
  if (contractCall) tx = await server.prepareTransaction(tx);
  const signed = TransactionBuilder.fromXDR(await wallet.sign(tx.toXDR()), PASSPHRASE);
  const sent = await server.sendTransaction(signed);
  if (sent.status !== "PENDING" && sent.status !== "DUPLICATE") {
    throw new Error("The network did not accept the transaction. Try again.");
  }
  const result = await server.pollTransaction(sent.hash, { attempts: 40 });
  if (result.status !== "SUCCESS") {
    throw new Error(result.status === "FAILED" ? "The transaction failed on the network." : "Still waiting for the network. Refresh in a minute.");
  }
  return { hash: sent.hash, value: result.returnValue && scValToNative(result.returnValue) };
}

// ---- Status and actions ----
function status(text, { bad = false, hash } = {}) {
  const box = $("status");
  box.textContent = text;
  box.className = bad ? "bad" : "";
  if (hash) {
    const link = document.createElement("a");
    Object.assign(link, { href: `${EXPLORER}/tx/${hash}`, target: "_blank", rel: "noopener", textContent: "View transaction" });
    box.append(" ", link);
  }
  box.hidden = !text;
}
async function act(label, work) {
  if (busy) return;
  busy = true;
  render();
  status(label);
  try {
    const { text, hash } = await work();
    status(text, { hash });
  } catch (error) {
    console.error(error);
    status(explain(error), { bad: true });
  } finally {
    busy = false;
    await refresh();
  }
}

// ---- Wallets ----
async function connectFreighter() {
  const { isConnected } = await freighter.isConnected();
  if (!isConnected) throw new Error("Freighter was not found. Install it, or use a demo wallet.");
  const access = await freighter.requestAccess();
  if (access.error) throw new Error("Freighter did not allow access.");
  const network = await freighter.getNetwork();
  if (network.networkPassphrase !== PASSPHRASE) throw new Error("Switch Freighter to Testnet, then connect again.");
  wallet = {
    address: access.address,
    async sign(transaction) {
      const signed = await freighter.signTransaction(transaction, { networkPassphrase: PASSPHRASE, address: access.address });
      if (signed.error) throw new Error("The transaction was not signed.");
      return signed.signedTxXdr;
    },
  };
}
function useDemoWallet() {
  let secret = localStorage.getItem(DEMO_KEY);
  if (!secret) {
    secret = Keypair.random().secret();
    localStorage.setItem(DEMO_KEY, secret);
  }
  const keys = Keypair.fromSecret(secret);
  wallet = {
    address: keys.publicKey(),
    async sign(transaction) {
      const tx = TransactionBuilder.fromXDR(transaction, PASSPHRASE);
      tx.sign(keys);
      return tx.toXDR();
    },
  };
}
async function getTestTokens() {
  try {
    await server.getAccount(wallet.address);
  } catch {
    const response = await fetch(`https://friendbot.stellar.org/?addr=${wallet.address}`);
    if (!response.ok) throw new Error("Stellar's test faucet is not responding. Try again in a minute.");
    for (let i = 0; i < 15; i++) {
      try { await server.getAccount(wallet.address); break; } catch { await new Promise((r) => setTimeout(r, 1000)); }
    }
  }
  // The issuer sells mock tokens for almost no test XLM. See testnet/7-faucet.sh.
  const operations = TOKENS.flatMap((token) => {
    const asset = new Asset(`m${token}`, addresses.issuer);
    return [
      Operation.changeTrust({ asset }),
      Operation.manageBuyOffer({ selling: Asset.native(), buying: asset, buyAmount: String(TEST_AMOUNT[token]), price: "0.00001" }),
    ];
  });
  const { hash } = await send(...operations);
  return { text: "Test tokens added.", hash };
}

// ---- Data ----
async function loadBalances() {
  const entries = await Promise.all(
    TOKENS.map(async (token) => {
      try { return [token, await view(new Contract(addresses[token]), "balance", address(wallet.address))]; }
      catch { return [token, 0n]; }
    }),
  );
  return Object.fromEntries(entries);
}
// The market has no list of repos by borrower, so read its storage directly.
async function loadRepos() {
  const instance = (await server.getLedgerEntries(market.getFootprint())).entries[0];
  const storage = scValToNative(xdr.ScVal.scvMap(instance.val.contractData.val.instance.storage));
  const last = Number(storage.NextId) - 1;
  const keys = Array.from({ length: last }, (_, i) =>
    xdr.LedgerKey.contractData(
      new xdr.LedgerKeyContractData({
        contract: address(addresses.market).address,
        key: xdr.ScVal.scvVec([symbol("Repo"), u64(i + 1)]),
        durability: xdr.ContractDataDurability.persistent,
      }),
    ),
  );
  const repos = [];
  for (let i = 0; i < keys.length; i += 200) {
    const { entries } = await server.getLedgerEntries(...keys.slice(i, i + 200));
    for (const { val } of entries) {
      const data = val.contractData;
      const repo = scValToNative(data.val);
      if (repo.borrower === wallet.address) {
        repos.push({ ...repo, id: scValToNative(data.key)[1], status: String(repo.status) });
      }
    }
  }
  return repos.sort((a, b) => Number(b.id - a.id));
}

// ---- Form and quote ----
const selectedPair = () => pairs.find((p) => p.collateral === $("collateral").value && p.cash === $("cash").value);
function fillSelect(select, values) {
  const previous = select.value;
  select.replaceChildren(...values.map((value) => new Option(nameOf(value), value)));
  if (values.includes(previous)) select.value = previous;
}
function pairChanged() {
  fillSelect($("cash"), pairs.filter((p) => p.collateral === $("collateral").value).map((p) => p.cash));
  const minimum = selectedPair().min_haircut_bps / 100;
  $("haircut").value = minimum;
  $("haircut-hint").textContent = `Smallest haircut for this pair: ${minimum}%. A larger one gives more room before liquidation.`;
  render();
  updateQuote();
}
function readTerms() {
  const pair = selectedPair();
  const quantity = parseAmount($("quantity").value);
  const haircut = Math.round(Number($("haircut").value) * 100);
  if (!quantity) throw new Error("Enter an amount above 0.");
  if (!(haircut >= pair.min_haircut_bps && haircut < 10000)) {
    throw new Error(`The haircut must be at least ${pair.min_haircut_bps / 100}% and below 100%.`);
  }
  return { collateral: pair.collateral, cash: pair.cash, quantity, haircut, term: Number($("term").value) };
}
async function updateQuote() {
  const run = ++quoteRun;
  currentQuote = null;
  let terms, quote, problem = "";
  try {
    terms = readTerms();
    quote = await view(market, "quote", termsValue(terms));
  } catch (error) {
    problem = explain(error);
  }
  if (run !== quoteRun) return; // A newer quote is on its way.
  $("quote-error").textContent = problem;
  if (quote) {
    currentQuote = { terms, quote };
    const cash = nameOf(terms.cash);
    $("q-now").textContent = `${format(quote.principal)} ${cash}`;
    $("q-back").textContent = `${format(quote.repurchase_price)} ${cash}`;
    $("q-cost").textContent = `${format(quote.repurchase_price - quote.principal)} ${cash}`;
    $("q-price").textContent = `1 ${nameOf(terms.collateral)} = ${format(quote.price, 4)} ${cash}`;
    $("q-date").textContent = when(Date.now() / 1000 + terms.term);
  } else {
    for (const id of ["q-now", "q-back", "q-cost", "q-price", "q-date"]) $(id).textContent = "–";
  }
  render();
}

// ---- Drawing ----
function render() {
  const collateral = nameOf($("collateral").value);
  $("connect").hidden = $("demo-wallet").hidden = Boolean(wallet);
  $("account").hidden = !wallet;
  $("tokens").hidden = !wallet;
  $("balance").textContent = wallet ? `You have ${format(balances[collateral] ?? 0n)} ${collateral}` : "";
  if (wallet) {
    $("address").textContent = `${wallet.address.slice(0, 5)}...${wallet.address.slice(-5)}`;
    $("address").href = `${EXPLORER}/account/${wallet.address}`;
  }
  const enough = currentQuote && (balances[collateral] ?? 0n) >= currentQuote.terms.quantity;
  $("open").disabled = busy || !wallet || !enough;
  $("open").textContent = !wallet ? "Connect a wallet to open" : currentQuote && !enough ? `Not enough ${collateral}` : "Open repo";
  for (const button of document.querySelectorAll("#tokens, #connect, #demo-wallet, #disconnect, .repo button")) button.disabled = busy;
}
function element(tag, text, className) {
  const node = document.createElement(tag);
  node.textContent = text;
  if (className) node.className = className;
  return node;
}
function drawRepos(repos) {
  if (!repos.length) {
    $("repos").replaceChildren(element("p", "No repos yet. Open one to see it here.", "hint"));
    return;
  }
  const now = Date.now() / 1000;
  $("repos").replaceChildren(
    ...repos.map((repo) => {
      const cash = nameOf(repo.cash), collateral = nameOf(repo.collateral);
      const active = repo.status === "Active", late = active && now >= Number(repo.deadline);
      const label = late ? "Past deadline" : { Active: "Active", Repurchased: "Bought back", Defaulted: "Defaulted" }[repo.status];
      const box = element("article", "", "repo");
      box.append(element("span", label, `tag ${late ? "late" : active ? "active" : ""}`));
      box.append(element("h3", `Repo ${repo.id}: ${format(repo.quantity)} ${collateral}`));
      const list = document.createElement("dl");
      const rows = [["Received", `${format(repo.principal)} ${cash}`], ["Buyback price", `${format(repo.repurchase_price)} ${cash}`]];
      if (active) rows.push(["Final deadline", when(repo.deadline)]);
      for (const [name, value] of rows) {
        const row = document.createElement("div");
        row.append(element("dt", name), element("dd", value));
        list.append(row);
      }
      box.append(list);
      if (late) box.append(element("p", "Anyone can now pay the debt for part of the collateral. You get the rest.", "hint"));
      else if (active) {
        const button = element("button", "Buy back");
        button.addEventListener("click", () => act("Buying back...", () => buyBack(repo)));
        box.append(button);
      }
      return box;
    }),
  );
}
async function refresh() {
  if (wallet) {
    const owner = wallet.address;
    try {
      const [newBalances, repos] = await Promise.all([loadBalances(), loadRepos()]);
      if (wallet?.address !== owner) return;
      balances = newBalances;
      drawRepos(repos);
    } catch (error) {
      console.error(error);
      $("repos").replaceChildren(element("p", "Could not load your repos. Try Refresh.", "error"));
    }
  }
  render();
}

// ---- Repo actions ----
async function openRepo() {
  const { terms, quote } = currentQuote;
  const minimum = (quote.principal * 995n) / 1000n; // Reject if the price moves more than 0.5%.
  const { hash, value } = await send(
    market.call("open_repo", address(wallet.address), termsValue(terms), i128(minimum)),
  );
  return { text: `Repo ${value} is open. You received about ${format(quote.principal)} ${nameOf(terms.cash)}.`, hash };
}
async function buyBack(repo) {
  // Allow 0.1% for interest until the transaction lands. The contract returns what it does not need.
  const debt = await view(market, "get_debt", u64(repo.id));
  const owed = debt > repo.repurchase_price ? debt : repo.repurchase_price;
  const { hash, value } = await send(market.call("repurchase", u64(repo.id), i128(owed + owed / 1000n)));
  return { text: `Bought back for ${format(value)} ${nameOf(repo.cash)}. Your collateral is back.`, hash };
}

// ---- Start ----
$("market").textContent = addresses.market;
$("market").href = `${EXPLORER}/contract/${addresses.market}`;
$("connect").addEventListener("click", () => act("Connecting...", async () => { await connectFreighter(); return { text: "Wallet connected." }; }));
$("demo-wallet").addEventListener("click", () => act("Loading demo wallet...", async () => { useDemoWallet(); return { text: "Demo wallet ready. Get test tokens if it is empty." }; }));
$("disconnect").addEventListener("click", () => {
  wallet = null;
  balances = {};
  $("repos").replaceChildren(element("p", "Connect a wallet to see your repos.", "hint"));
  status("");
  render();
});
$("tokens").addEventListener("click", () => act("Getting test tokens...", getTestTokens));
$("refresh").addEventListener("click", refresh);
$("form").addEventListener("submit", (event) => {
  event.preventDefault();
  if (currentQuote && wallet) act("Opening your repo...", openRepo);
});
$("collateral").addEventListener("change", pairChanged);
$("cash").addEventListener("change", pairChanged);
let typing;
for (const id of ["quantity", "haircut", "term"]) {
  $(id).addEventListener("input", () => {
    currentQuote = null;
    render();
    clearTimeout(typing);
    typing = setTimeout(updateQuote, 300);
  });
}
try {
  pairs = await view(market, "get_pairs");
  fillSelect($("collateral"), [...new Set(pairs.map((p) => p.collateral))]);
  pairChanged();
} catch (error) {
  console.error(error);
  status("Could not reach Stellar testnet. Reload the page to try again.", { bad: true });
}
