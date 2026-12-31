<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Support\Facades\DB;
use Pterodactyl\Support\Snowflake;

return new class extends Migration
{
    public function up(): void
    {
        $tables = ['users','nodes','servers','mounts','eggs','backups','nests','locations','allocations'];
        foreach ($tables as $table) {
            if (! DB::getSchemaBuilder()->hasTable($table) || ! DB::getSchemaBuilder()->hasColumn($table, 'uuid')) {
                continue;
            }
            DB::table($table)->get(['id'])->each(function ($row) use ($table): void {
                DB::table($table)->where('id', $row->id)->update(['uuid' => Snowflake::generate()]);
            });
        }
    }

    public function down(): void {}
};