/*
 * Copyright (c) 2026 NedcloarBR
 *
 * This program is free software; you can redistribute it and/or modify it
 * under the terms and conditions of the GNU General Public License,
 * version 2, as published by the Free Software Foundation.
 *
 * This program is distributed in the hope it will be useful, but WITHOUT
 * ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or
 * FITNESS FOR A PARTICULAR PURPOSE.  See the GNU General Public License for
 * more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program.  If not, see <http://www.gnu.org/licenses/>.
 */
#include <switch.h>
#include "usbl_ncm_shim.h"

Result usblNcmOpenContentStorageFwd(Service *s, NcmContentStorage *out, u8 storage_id) {
    return serviceDispatchIn(s, 4, storage_id,
        .out_num_objects = 1,
        .out_objects = &out->s,
    );
}
