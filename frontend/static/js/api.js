'use strict';

/* Tauri 命令层：所有后端交互都通过 invoke，不再模拟 HTTP 请求。 */
const invoke = (window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke) ||
    (window.__TAURI__ && window.__TAURI__.invoke);

if (!invoke) {
    throw new Error('未检测到 Tauri 运行环境，请在礼记应用中打开');
}

async function call(cmd, args) {
    try {
        return await invoke(cmd, args || {});
    } catch (e) {
        throw new Error(typeof e === 'string' ? e : (e && e.message) || '操作失败');
    }
}

const api = {
    /* 页面数据 */
    dashboard: () => call('get_dashboard'),
    stats: () => call('get_stats'),
    bills: () => call('get_bills'),
    bill: id => call('get_bill', { id }),
    expenses: () => call('get_expenses'),

    /* 礼单 */
    createBill: d => call('create_bill', { name: d.name, date: d.date }),
    updateBill: (id, d) => call('update_bill', { id, name: d.name, date: d.date }),
    deleteBill: id => call('delete_bill', { id }),

    /* 收礼明细 */
    createPerson: (billId, d) => call('create_person', {
        billId, name: d.name, relationId: Number(d.relation_id),
        amount: Number(d.amount), note: d.note || ''
    }),
    updatePerson: (id, d) => call('update_person', {
        id, billId: Number(d.bill_id), name: d.name, relationId: Number(d.relation_id),
        amount: Number(d.amount), note: d.note || ''
    }),
    deletePerson: id => call('delete_person', { id }),

    /* 随礼 */
    createExpense: d => call('create_expense', {
        name: d.name, amount: Number(d.amount), date: d.date,
        relationId: Number(d.relation_id), cateId: Number(d.cate_id)
    }),
    updateExpense: (id, d) => call('update_expense', {
        id, name: d.name, amount: Number(d.amount), date: d.date,
        relationId: Number(d.relation_id), cateId: Number(d.cate_id)
    }),
    deleteExpense: id => call('delete_expense', { id }),

    /* 关系 / 分类 */
    addManage: (kind, name) => call('add_manage', { kind, name }),
    updateManage: (kind, id, name) => call('update_manage', { kind, id, name }),
    deleteManage: (kind, id) => call('delete_manage', { kind, id }),

    /* 导入导出：文件读取后转 base64 传入，导出由后端直接写到下载目录 */
    importBills: data => call('import_bills', { data }),
    importExpenses: data => call('import_expenses', { data }),
    exportBills: () => call('export_bills'),
    exportExpenses: () => call('export_expenses'),
    downloadTemplate: kind => call('download_template', { kind })
};
