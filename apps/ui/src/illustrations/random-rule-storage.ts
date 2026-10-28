import { deserializeRandomRules, loadRandomRules, saveRandomRules, type RandomSelectionRules } from "./batch-selection";

const DATABASE = "renovel-illustration-preferences";
const STORE = "random-selection";

function openDatabase(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    let blocked = false;
    const request = indexedDB.open(DATABASE, 1);
    request.onupgradeneeded = () => request.result.createObjectStore(STORE);
    request.onerror = () => reject(request.error);
    request.onblocked = () => { blocked = true; reject(new Error("配置存储正在升级，请关闭其他应用窗口后重试。")); };
    request.onsuccess = () => { if (blocked) request.result.close(); else resolve(request.result); };
  });
}

async function transact<T>(mode: IDBTransactionMode, action: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const database = await openDatabase();
  try {
    return await new Promise<T>((resolve, reject) => {
      const transaction = database.transaction(STORE, mode);
      const request = action(transaction.objectStore(STORE));
      transaction.oncomplete = () => resolve(request.result);
      transaction.onabort = () => reject(transaction.error ?? new Error("配置保存未完成，请重试。"));
      transaction.onerror = () => reject(transaction.error);
    });
  } finally { database.close(); }
}

export async function loadPersistentRandomRules(projectId: string): Promise<RandomSelectionRules> {
  const stored: unknown = await transact("readonly", store => store.get(projectId));
  return deserializeRandomRules(typeof stored === "string" ? stored : null, loadRandomRules(projectId));
}

export async function savePersistentRandomRules(projectId: string, rules: RandomSelectionRules): Promise<void> {
  // Chapter-resume caches can exhaust localStorage; commit preferences separately before applying selection.
  await transact("readwrite", store => store.put(JSON.stringify(rules), projectId));
  saveRandomRules(projectId, rules);
}
