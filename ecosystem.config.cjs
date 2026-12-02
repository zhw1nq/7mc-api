module.exports = {
  apps: [
    {
      name: '7mc-api-web',
      script: './7mc-api',
      cwd: '/mnt/srv/applications-prod/7mc-api',
      interpreter: 'none',
      instances: 1,
      exec_mode: 'fork',
      autorestart: true,
      watch: false,
      max_memory_restart: '512M',
      kill_timeout: 5000,
      exp_backoff_restart_delay: 100,
      time: true,
      env: {
        ENV_FILE: '.env.production.web',
      },
    },
    {
      name: '7mc-api-game',
      script: './7mc-api',
      cwd: '/mnt/srv/applications-prod/7mc-api',
      interpreter: 'none',
      instances: 1,
      exec_mode: 'fork',
      autorestart: true,
      watch: false,
      max_memory_restart: '512M',
      kill_timeout: 5000,
      exp_backoff_restart_delay: 100,
      time: true,
      env: {
        ENV_FILE: '.env.production.game',
      },
    },
  ],
};
