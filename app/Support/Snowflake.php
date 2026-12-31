<?php

namespace Pterodactyl\Support;

class Snowflake
{
    public static function generate(): string
    {
        $time = (int) (microtime(true) * 1000);
        $worker = random_int(0, 1023);
        $sequence = random_int(0, 4095);

        $id = (($time - 1288834974657) << 22) | ($worker << 12) | $sequence;

        return (string) $id;
    }
}