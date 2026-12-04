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
#pragma once
#include <stratosphere.hpp>

namespace ams::mitm::usbl {

    /* Registers with psc so drives that drop off the bus because the console is going to sleep can be told apart from real removals. */
    void StartPowerStateMonitor();

    /* True from the sleep request until shortly after the console is fully awake again. */
    bool IsInSleepTransition();

    /* Whether the console has been fully awake for `span` (and is not going to sleep). */
    bool HasBeenAwakeFor(TimeSpan span);

    /* Since the console was last fully awake; zero while asleep or before the first sleep. */
    TimeSpan GetTimeAwake();

}
