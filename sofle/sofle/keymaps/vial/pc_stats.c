// Uso e temperatura de CPU/GPU na tela do lado sem USB.
// Copie para keymaps/vial/ e inclua no keymap.c ANTES do oled.c.
//
// PC --(Raw HID)--> metade no USB --(split RPC)--> metade sem USB --> OLED

#include <string.h>
#include "transactions.h"

#define PC_STATS_CMD     0xA0  // comando proprio (VIA/Vial nao usam)
#define PC_STATS_NA      0xFF  // valor indisponivel
#define PC_STATS_TIMEOUT 5000  // ms sem dados ate voltar ao logo
#define PC_STATS_SYNC_MS 500   // intervalo de envio entre as metades

typedef struct {
    uint8_t cpu_load;
    uint8_t cpu_temp;
    uint8_t gpu_load;
    uint8_t gpu_temp;
} pc_stats_t;

static pc_stats_t pc_stats;
static uint32_t   pc_stats_time  = 0;
static bool       pc_stats_valid = false;

static bool pc_stats_fresh(void) {
    if (pc_stats_valid && timer_elapsed32(pc_stats_time) > PC_STATS_TIMEOUT) {
        pc_stats_valid = false;
    }
    return pc_stats_valid;
}

static void pc_stats_store(const void *src) {
    memcpy(&pc_stats, src, sizeof(pc_stats));
    pc_stats_time  = timer_read32();
    pc_stats_valid = true;
}

// Metade no USB: recebe do PC. O Vial devolve o buffer ao PC sozinho,
// por isso nao se chama raw_hid_send() aqui.
void raw_hid_receive_kb(uint8_t *data, uint8_t length) {
    if (data[0] == PC_STATS_CMD && length > sizeof(pc_stats_t)) {
        pc_stats_store(&data[1]);
    } else {
        data[0] = 0xFF;  // id_unhandled
    }
}

// Metade sem USB: recebe da outra metade.
static void pc_stats_slave_handler(uint8_t in_len, const void *in_data, uint8_t out_len, void *out_data) {
    if (in_len == sizeof(pc_stats_t)) {
        pc_stats_store(in_data);
    }
}

void keyboard_post_init_user(void) {
    transaction_register_rpc(USER_SYNC_PC_STATS, pc_stats_slave_handler);
}

void housekeeping_task_user(void) {
    static uint32_t last_sync = 0;

    if (!is_keyboard_master() || !pc_stats_fresh()) return;
    if (timer_elapsed32(last_sync) < PC_STATS_SYNC_MS) return;

    last_sync = timer_read32();
    transaction_rpc_send(USER_SYNC_PC_STATS, sizeof(pc_stats), &pc_stats);
}

// Escreve uma linha de 5 caracteres, ex.: " 45% " ou "100C "
static void pc_stats_line(uint8_t row, uint8_t value, char unit) {
    char text[6] = "  -- ";

    if (value != PC_STATS_NA) {
        text[0] = value >= 100 ? '0' + value / 100 : ' ';
        text[1] = value >= 10 ? '0' + (value / 10) % 10 : ' ';
        text[2] = '0' + value % 10;
        text[3] = unit;
    }
    oled_set_cursor(0, row);
    oled_write(text, false);
}

// Retorna false quando nao ha dados recentes: o oled.c mostra o logo.
static bool render_pc_stats(void) {
    static bool showing = false;

    if (!pc_stats_fresh()) {
        if (showing) {
            oled_clear();  // tambem volta o cursor para 0,0
            showing = false;
        }
        return false;
    }

    if (!showing) {
        oled_clear();
        showing = true;
    }

    oled_set_cursor(0, 1);
    oled_write_P(PSTR(" CPU "), true);
    pc_stats_line(3, pc_stats.cpu_load, '%');
    pc_stats_line(5, pc_stats.cpu_temp, 'C');

    oled_set_cursor(0, 9);
    oled_write_P(PSTR(" GPU "), true);
    pc_stats_line(11, pc_stats.gpu_load, '%');
    pc_stats_line(13, pc_stats.gpu_temp, 'C');
    return true;
}
